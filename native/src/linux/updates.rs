//! Updates for the official, user-owned Linux x64 Canary tarball.
use crate::update_task::UpdateTask;
use flate2::read::GzDecoder;
use serde_json::Value;
use sha2::{Digest, Sha256};
use soup::{gio::{self, prelude::*}, prelude::SessionExt, Message, MessageFlags, Session, Status};
use url::Url;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{fs::{MetadataExt, OpenOptionsExt, PermissionsExt}, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const FEED: &str = "https://raw.githubusercontent.com/zeroformai/rove/refs/heads/update-feed/updates.json";
const ASSETS: &str = "https://github.com/zeroformai/rove/releases/download/canary";
const LEGACY_ASSETS: &str = "https://github.com/haitang000/RoveBrowser/releases/download/canary";
const MARKER: &str = ".rove-linux-portable";
const MARKER_CONTENT: &str = "rove-linux-x64-v1\n";
const CLEANUP_ARG: &str = "--rove-linux-update=";
const PACKAGE_LIMIT: usize = 128 * 1024 * 1024;
const BINARY_LIMIT: usize = 96 * 1024 * 1024;

type Build = (u64, u64);

pub enum Check {
    Current,
    Ready(Download),
}

pub struct Download {
    pub id: String,
    pub version: String,
    binary: Vec<u8>,
}

struct Release {
    version: String,
    asset: String,
    entry: String,
    checksum: String,
}

fn running_build() -> Option<Build> {
    let positive = |value: &str| value.parse::<u64>().ok().filter(|run| *run > 0);
    Some((
        positive(option_env!("ROVE_CANARY_RUN")?)?,
        positive(option_env!("ROVE_CANARY_ATTEMPT")?)?,
    ))
}

fn token_is_valid(token: &str) -> bool {
    token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit())
}

fn portable_target() -> Result<PathBuf, String> {
    if !cfg!(target_arch = "x86_64") || running_build().is_none() {
        return Err("此 Linux 构建不支持自动更新，请安装官方 Canary 便携包。".into());
    }
    let path = std::env::current_exe().map_err(|e| format!("无法定位当前 Rove：{e}"))?;
    let uid = fs::metadata("/proc/self").map_err(|e| format!("无法识别当前 Linux 用户：{e}"))?.uid();
    let safe_owner = |p: &Path, is_file: bool| fs::symlink_metadata(p).is_ok_and(|meta|
        uid != 0 && meta.uid() == uid && meta.mode() & 0o022 == 0
            && if is_file { meta.is_file() } else { meta.is_dir() }
    );
    if !safe_owner(&path, true) || !path.parent().is_some_and(|dir| safe_owner(dir, false)) {
        return Err("请在当前用户独占且可写的目录中运行 Rove，自动更新不支持提权。".into());
    }
    if path.file_name().and_then(|p| p.to_str()) != Some("rove")
        || !path.parent().is_some_and(|p| {
            let marker = p.join(MARKER);
            fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == MARKER_CONTENT.len() as u64)
                && fs::read_to_string(marker).as_deref().is_ok_and(|s| s == MARKER_CONTENT)
        })
    {
        return Err("当前安装不支持自动替换，请使用官方 Canary 便携包。".into());
    }
    Ok(path)
}

fn lookup(body: &[u8], installed: Build, commit: Option<&str>) -> Result<Option<Release>, String> {
    const INVALID: &str = "无法读取 Linux Canary 更新清单。";
    let feed: Value = serde_json::from_slice(body).map_err(|_| INVALID)?;
    let entry = feed.get("canary").ok_or(INVALID)?;
    if entry["tag_name"] != "canary" || entry["draft"] != false || entry["prerelease"] != true {
        return Err(INVALID.into());
    }
    let body = entry["body"].as_str().ok_or(INVALID)?;
    let manifest = body.lines().find_map(|line|
        line.strip_prefix("<!-- rove-canary: ")?.strip_suffix(" -->")
    ).ok_or(INVALID)?;
    let build: Value = serde_json::from_str(manifest).map_err(|_| INVALID)?;
    let sequence = (
        build["run"].as_u64().filter(|n| *n > 0).ok_or(INVALID)?,
        build["attempt"].as_u64().filter(|n| *n > 0).ok_or(INVALID)?,
    );
    let same_commit = commit.map(str::trim)
        .filter(|sha| sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .is_some_and(|sha| build["commit"].as_str().is_some_and(|remote| sha.eq_ignore_ascii_case(remote)));
    if same_commit || sequence <= installed {
        return Ok(None);
    }
    // The compiler-version string must not introduce separators or options
    // into the release URL or the single archive member we extract.
    let version = build["version"].as_str().filter(|s|
        s.len() <= 64 && s.as_bytes().first().is_some_and(u8::is_ascii_digit)
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-.".contains(&c))
    ).ok_or(INVALID)?;
    let bundle = format!("Rove-{version}-linux-x64");
    let name = format!("Rove-{version}-canary.{}.{}-linux-x64.tar.gz", sequence.0, sequence.1);
    let asset_url = format!("{ASSETS}/{name}");
    let asset = entry["assets"].as_array()
        .and_then(|items| items.iter().find(|asset| asset["name"] == name))
        .ok_or("这一版 Canary 还没有发布 Linux x64 更新包。")?;
    // Accept the legacy link in the feed but fetch directly from the new slug.
    // Otherwise GitHub's initial same-host redirect fails the CDN-only policy.
    if asset["browser_download_url"] != asset_url
        && asset["browser_download_url"] != format!("{LEGACY_ASSETS}/{name}")
    {
        return Err(INVALID.into());
    }
    let checksum = asset["digest"].as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("Linux 更新包缺少 SHA-256 校验值。")?;
    Ok(Some(Release {
        version: format!("{version}-canary.{}.{}", sequence.0, sequence.1),
        asset: asset_url,
        entry: format!("{bundle}/rove"),
        checksum: checksum.to_ascii_lowercase(),
    }))
}

fn asset_redirect(from: &Url, location: &str) -> Option<Url> {
    let url = from.join(location).ok()?;
    (url.scheme() == "https"
        && url.username().is_empty() && url.password().is_none() && url.port().is_none()
        && url.fragment().is_none()
        && matches!(url.host_str(), Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")))
        .then_some(url)
}

fn read_update(task: &UpdateTask, mut input: impl Read, max: usize, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut buffer = [0u8; 32 * 1024];
    loop {
        task.ensure_active()?;
        if Instant::now() >= deadline {
            return Err("读取 GitHub 更新数据超时。".into());
        }
        let len = input.read(&mut buffer).map_err(|error| format!("无法读取 GitHub 更新数据：{error}"))?;
        if len == 0 {
            return Ok(output);
        }
        if output.len() + len > max {
            return Err("更新数据超过大小上限。".into());
        }
        output.extend_from_slice(&buffer[..len]);
    }
}

fn fetch(task: &UpdateTask, url: &str, redirects: bool, seconds: u64, max: usize) -> Result<Vec<u8>, String> {
    // Use the same system HTTP/TLS stack as WebKitGTK. Never invoke an
    // external executable; validate every GitHub CDN redirect before opening it.
    let session = Session::new();
    session.set_timeout(seconds.min(20) as u32);
    session.set_user_agent("Rove Linux Updater");
    let mut url = Url::parse(url).map_err(|_| "Linux 更新地址无效。")?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    for _ in 0..=4 {
        task.ensure_active()?;
        if Instant::now() >= deadline {
            return Err("读取 GitHub 更新数据超时。".into());
        }
        let msg = Message::new("GET", url.as_str()).map_err(|_| "Linux 更新地址无效。")?;
        msg.set_flags(MessageFlags::NO_REDIRECT);
        // The release digest describes the raw uploaded archive.
        if let Some(headers) = msg.request_headers() {
            headers.replace("Accept-Encoding", "identity");
        }
        let body = session.send(&msg, None::<&gio::Cancellable>)
            .map_err(|error| format!("无法连接 GitHub 更新服务：{error}"))?;
        let status = msg.status();
        let headers = msg.response_headers().ok_or("GitHub 更新响应没有标头。")?;
        if status == Status::Ok {
            if headers.content_length() > max as i64 {
                return Err("更新数据超过大小上限。".into());
            }
            return read_update(task, body.into_read(), max, deadline);
        }
        if !redirects || !matches!(status, Status::MovedPermanently | Status::Found | Status::SeeOther | Status::TemporaryRedirect | Status::PermanentRedirect) {
            return Err(format!("GitHub 更新请求失败（{status:?}）。"));
        }
        url = headers.one("Location").and_then(|location| asset_redirect(&url, &location))
            .ok_or("拒绝未经验证的 Linux 更新下载地址。")?;
    }
    Err("GitHub 更新下载重定向次数过多。".into())
}

struct TempFile(PathBuf);

impl TempFile {
    fn create(dir: &Path, prefix: &str) -> Result<(Self, File), String> {
        let path = dir.join(format!("{prefix}{}", uuid::Uuid::new_v4().simple()));
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600)
            .open(&path).map_err(|e| format!("无法写入 Linux 更新文件：{e}"))?;
        Ok((Self(path), file))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn unpack(archive: &[u8], release: &Release) -> Result<Vec<u8>, String> {
    if format!("{:x}", Sha256::digest(archive)) != release.checksum {
        return Err("Linux 更新包校验失败，未安装。".into());
    }
    // Never extract onto disk. Only read the expected regular-file member
    // from the compressed stream, with limits on both member and total data.
    let decoder = GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder.take(PACKAGE_LIMIT as u64));
    let error = |e| format!("无法读取 Linux 更新压缩包：{e}");
    let mut binary = None;
    for item in tar.entries().map_err(error)? {
        let entry = item.map_err(error)?;
        if entry.path_bytes().as_ref() != release.entry.as_bytes() {
            continue;
        }
        if !entry.header().entry_type().is_file() || entry.size() > BINARY_LIMIT as u64 || binary.is_some() {
            return Err("Linux 更新包的程序文件无效。".into());
        }
        let size = entry.size() as usize;
        let mut bytes = Vec::new();
        entry.take(BINARY_LIMIT as u64 + 1).read_to_end(&mut bytes).map_err(error)?;
        if bytes.len() != size {
            return Err("Linux 更新包的程序文件不完整。".into());
        }
        binary = Some(bytes);
    }
    let binary = binary.ok_or("Linux 更新包没有程序文件。")?;
    if !binary.starts_with(b"\x7fELF\x02\x01") || binary.get(18..20) != Some(&[62, 0]) {
        return Err("Linux 更新包没有有效的 x64 程序。".into());
    }
    Ok(binary)
}

pub fn check(task: &UpdateTask, progress: impl FnOnce(&str)) -> Result<Check, String> {
    portable_target()?;
    let installed = running_build().ok_or("无法识别当前 Canary 构建。")?;
    let metadata = fetch(task, FEED, false, 20, 1024 * 1024)?;
    let Some(release) = lookup(&metadata, installed, option_env!("ROVE_CANARY_COMMIT"))? else {
        return Ok(Check::Current);
    };
    task.ensure_active()?;
    progress(&release.version);
    let cache_key = format!("linux-{}", release.version);
    let cached = crate::update_cache::open(&cache_key, PACKAGE_LIMIT as u64).and_then(|mut file| {
        let mut archive = Vec::new();
        file.read_to_end(&mut archive).ok()?;
        unpack(&archive, &release).ok()
    });
    let binary = match cached {
        Some(binary) => binary,
        None => {
            let archive = fetch(task, &release.asset, true, 180, PACKAGE_LIMIT)?;
            task.ensure_active()?;
            let binary = unpack(&archive, &release)?;
            crate::update_cache::store(&cache_key, |file| file.write_all(&archive));
            binary
        }
    };
    Ok(Check::Ready(Download {
        id: uuid::Uuid::new_v4().simple().to_string(),
        version: release.version,
        binary,
    }))
}

pub struct Restart {
    target: PathBuf,
    backup: PathBuf,
    token: String,
}

impl Download {
    pub fn install(&self) -> Result<Restart, String> {
        replace(portable_target()?, &self.binary)
    }
}

fn replace(target: PathBuf, binary: &[u8]) -> Result<Restart, String> {
    let dir = target.parent().ok_or("无法识别安装目录。")?;
    let (stage, mut file) = TempFile::create(dir, ".rove-linux-stage-")?;
    file.write_all(binary).and_then(|_| file.set_permissions(fs::Permissions::from_mode(0o755)))
        .and_then(|_| file.sync_all()).map_err(|e| format!("无法准备 Linux 更新：{e}"))?;
    drop(file);
    let token = uuid::Uuid::new_v4().simple().to_string();
    let backup = dir.join(format!(".rove-linux-previous-{token}"));
    fs::hard_link(&target, &backup).map_err(|e| format!("无法备份当前 Rove：{e}"))?;
    if let Err(error) = fs::rename(&stage.0, &target) {
        let _ = fs::remove_file(&backup);
        return Err(format!("无法替换当前 Rove：{error}"));
    }
    Ok(Restart { target, backup, token })
}

impl Restart {
    pub fn start(&self) -> Result<(), String> {
        let error = Command::new(&self.target).arg(format!("{CLEANUP_ARG}{}", self.token)).exec();
        // exec returns only on failure. Drop rolls back the previous version.
        Err(format!("无法重启 Rove，正在恢复上一版：{error}"))
    }
}

impl Drop for Restart {
    fn drop(&mut self) {
        if let Err(e) = fs::rename(&self.backup, &self.target) {
            eprintln!("Rove update rollback: {e}");
        }
    }
}

pub fn clean_previous() {
    let Some(token) = std::env::args_os().skip(1).find_map(|arg|
        arg.to_str()?.strip_prefix(CLEANUP_ARG).filter(|value| token_is_valid(value)).map(str::to_owned)
    ) else { return };
    if let Ok(target) = portable_target() {
        if let Some(dir) = target.parent() {
            let _ = fs::remove_file(dir.join(format!(".rove-linux-previous-{token}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feed(digest: &str, url: &str) -> Vec<u8> {
        serde_json::to_vec(&json!({"canary":{
            "tag_name":"canary", "draft":false, "prerelease":true,
            "body":"<!-- rove-canary: {\"version\":\"0.1.5\",\"run\":50,\"attempt\":2,\"commit\":\"f99534f3508fdff6f7d17faf0a28d7cb54c99e38\"} -->",
            "assets":[{"name":"Rove-0.1.5-canary.50.2-linux-x64.tar.gz","digest":digest,"browser_download_url":url}]
        }})).unwrap()
    }

    #[test]
    fn newer_runs_and_attempts_only_accept_exact_linux_assets_with_a_digest() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        let url = format!("{ASSETS}/Rove-0.1.5-canary.50.2-linux-x64.tar.gz");
        let valid = feed(&digest, &url);
        let same = Some("F99534F3508FDFF6F7D17FAF0A28D7CB54C99E38");
        assert!(lookup(&valid, (49, 1), same).unwrap().is_none());
        assert!(lookup(&valid, (50, 1), same).unwrap().is_none());
        assert!(lookup(&valid, (50, 2), None).unwrap().is_none());
        assert!(lookup(&valid, (51, 1), None).unwrap().is_none());
        let release = lookup(&valid, (50, 1), None).unwrap().unwrap();
        assert_eq!(release.entry, "Rove-0.1.5-linux-x64/rove");
        assert_eq!(release.version, "0.1.5-canary.50.2");
        assert_eq!(release.asset, url);
        let legacy = format!("{LEGACY_ASSETS}/Rove-0.1.5-canary.50.2-linux-x64.tar.gz");
        assert_eq!(lookup(&feed(&digest, &legacy), (50, 1), None).unwrap().unwrap().asset, url);
        assert!(lookup(&feed(&digest, &(legacy + "?different")), (50, 1), None).is_err());
        assert!(lookup(&feed("", &url), (49, 5), None).is_err());
        assert!(lookup(&feed(&digest, "https://example.org/rove.tar.gz"), (49, 5), None).is_err());
    }

    #[test]
    fn restricts_cdn_redirects_and_caps_response_bytes() {
        let initial = Url::parse(ASSETS).unwrap();
        assert!(asset_redirect(&initial, "https://release-assets.githubusercontent.com/asset?signed=1").is_some());
        for bad in ["http://release-assets.githubusercontent.com/asset", "https://release-assets.githubusercontent.com.evil.test/asset", "https://name@release-assets.githubusercontent.com/asset", "https://release-assets.githubusercontent.com:444/asset", "/unexpected"] {
            assert!(asset_redirect(&initial, bad).is_none());
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        assert_eq!(read_update(&UpdateTask::default(), b"test".as_slice(), 4, deadline).unwrap(), b"test");
        assert!(read_update(&UpdateTask::default(), b"test!".as_slice(), 4, deadline).is_err());
    }

    #[test]
    #[ignore = "downloads the public Canary asset from GitHub"]
    fn live_feed_and_archive_without_external_tools() {
        let metadata = fetch(&UpdateTask::default(), FEED, false, 20, 1024 * 1024).unwrap();
        let release = lookup(&metadata, (0, 0), None).unwrap().unwrap();
        let archive = fetch(&UpdateTask::default(), &release.asset, true, 90, PACKAGE_LIMIT).unwrap();
        assert!(unpack(&archive, &release).is_ok());
    }

    #[test]
    fn rejects_non_regular_archive_member_even_with_matching_digest() {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(tar::EntryType::Symlink);
        header.set_size(0);
        header.set_mode(0o755);
        let entry = "Rove-0.1.5-linux-x64/rove";
        builder.append_link(&mut header, entry, "another-file").unwrap();
        let archive = builder.into_inner().unwrap().finish().unwrap();
        let release = Release {
            version: String::new(),
            asset: String::new(),
            entry: entry.into(),
            checksum: format!("{:x}", Sha256::digest(&archive)),
        };
        assert!(unpack(&archive, &release).is_err());
    }

    #[test]
    fn verified_tarball_stages_only_the_executable_and_failed_restart_rolls_back() {
        let dir = std::env::temp_dir().join(format!("rove-linux-update-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&dir).unwrap();
        let template = fs::read("/usr/bin/true").unwrap();
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        for (name, bytes) in [
            ("Rove-0.1.5-linux-x64/rove", template.as_slice()),
            ("Rove-0.1.5-linux-x64/unrelated", b"not extracted".as_slice()),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o755);
            header.set_size(bytes.len() as u64);
            header.set_cksum();
            builder.append_data(&mut header, name, bytes).unwrap();
        }
        let archive = builder.into_inner().unwrap().finish().unwrap();
        let mut release = Release {
            version: "0.1.5-canary.50.2".into(),
            asset: String::new(),
            entry: "Rove-0.1.5-linux-x64/rove".into(),
            checksum: "00".repeat(32),
        };
        assert!(unpack(&archive, &release).is_err());
        release.checksum = format!("{:x}", Sha256::digest(&archive));
        assert_eq!(unpack(&archive, &release).unwrap(), template);
        assert!(!dir.join("unrelated").exists());
        let installed = dir.join("rove");
        fs::write(&installed, b"old").unwrap();
        let restart = replace(installed.clone(), b"not executable").unwrap();
        assert_eq!(fs::read(&installed).unwrap(), b"not executable");
        assert_eq!(fs::read(&restart.backup).unwrap(), b"old");
        fs::set_permissions(&installed, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(restart.start().is_err());
        drop(restart);
        assert_eq!(fs::read(&installed).unwrap(), b"old");
        fs::remove_dir_all(dir).unwrap();
    }
}
