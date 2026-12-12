//! Updates for the official, user-owned Linux x64 Canary tarball.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::{fs::{MetadataExt, OpenOptionsExt, PermissionsExt}, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const FEED: &str = "https://raw.githubusercontent.com/haitang000/RoveBrowser/refs/heads/update-feed/updates.json";
const ASSETS: &str = "https://github.com/haitang000/RoveBrowser/releases/download/canary";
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

fn lookup(body: &[u8], installed: Build) -> Result<Option<Release>, String> {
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
    if sequence <= installed {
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
    if asset["browser_download_url"] != asset_url {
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

fn bounded_output(command: &mut Command, max: usize) -> Result<Vec<u8>, String> {
    let mut child = command.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped())
        .spawn().map_err(|e| format!("无法启动更新工具：{e}"))?;
    let mut output = Vec::new();
    let read = child.stdout.take().ok_or("无法读取更新数据。")?
        .take(max as u64 + 1).read_to_end(&mut output);
    if read.is_err() || output.len() > max {
        let _ = child.kill();
        let _ = child.wait();
        return Err("更新数据超过大小上限或读取失败。".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("无法读取更新数据（{status}）。"));
    }
    Ok(output)
}

fn fetch(url: &str, redirects: bool, seconds: &str, max: usize) -> Result<Vec<u8>, String> {
    // The feed URL and initial package URL are fixed/validated. Redirects
    // are only needed for GitHub's asset CDN, and cannot leave HTTPS.
    let mut command = Command::new("/usr/bin/curl");
    command.args(["-q", "--fail", "--silent", "--proto", "=https", "--proto-redir", "=https",
        "--connect-timeout", "8", "--max-time", seconds]);
    if redirects {
        command.args(["--location", "--max-redirs", "4"]);
    }
    bounded_output(command.args(["--", url]), max)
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
    let (tmp, mut file) = TempFile::create(&std::env::temp_dir(), ".rove-linux-archive-")?;
    file.write_all(archive).map_err(|e| format!("无法缓存更新包：{e}"))?;
    drop(file);
    // Extract to stdout only. Symlinks, hard links and other archive paths
    // never modify the filesystem; the only install target is our own rove.
    let binary = bounded_output(Command::new("/usr/bin/tar")
        .env_remove("TAR_OPTIONS").env_remove("GZIP")
        .args(["--extract", "--gzip", "--to-stdout", "--occurrence=1", "--file"])
        .arg(&tmp.0).arg("--").arg(&release.entry), BINARY_LIMIT)?;
    if !binary.starts_with(b"\x7fELF\x02\x01") || binary.get(18..20) != Some(&[62, 0]) {
        return Err("Linux 更新包没有有效的 x64 程序。".into());
    }
    Ok(binary)
}

pub fn check(progress: impl FnOnce(&str)) -> Result<Check, String> {
    portable_target()?;
    let installed = running_build().ok_or("无法识别当前 Canary 构建。")?;
    let metadata = fetch(FEED, false, "20", 1024 * 1024)?;
    let Some(release) = lookup(&metadata, installed)? else {
        return Ok(Check::Current);
    };
    progress(&release.version);
    let archive = fetch(&release.asset, true, "180", PACKAGE_LIMIT)?;
    let binary = unpack(&archive, &release)?;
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
            "body":"<!-- rove-canary: {\"version\":\"0.1.5\",\"run\":50,\"attempt\":2} -->",
            "assets":[{"name":"Rove-0.1.5-canary.50.2-linux-x64.tar.gz","digest":digest,"browser_download_url":url}]
        }})).unwrap()
    }

    #[test]
    fn newer_runs_and_attempts_only_accept_exact_linux_assets_with_a_digest() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        let url = format!("{ASSETS}/Rove-0.1.5-canary.50.2-linux-x64.tar.gz");
        let valid = feed(&digest, &url);
        assert!(lookup(&valid, (50, 2)).unwrap().is_none());
        assert!(lookup(&valid, (51, 1)).unwrap().is_none());
        let release = lookup(&valid, (50, 1)).unwrap().unwrap();
        assert_eq!(release.entry, "Rove-0.1.5-linux-x64/rove");
        assert_eq!(release.version, "0.1.5-canary.50.2");
        assert!(lookup(&feed("", &url), (49, 5)).is_err());
        assert!(lookup(&feed(&digest, "https://example.org/rove.tar.gz"), (49, 5)).is_err());
    }

    #[test]
    fn verified_tarball_stages_only_the_executable_and_failed_restart_rolls_back() {
        let dir = std::env::temp_dir().join(format!("rove-linux-update-test-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir(&dir).unwrap();
        let bundle = dir.join("Rove-0.1.5-linux-x64");
        fs::create_dir(&bundle).unwrap();
        let template = fs::read("/usr/bin/true").unwrap();
        fs::write(bundle.join("rove"), &template).unwrap();
        fs::write(bundle.join("unrelated"), "not extracted").unwrap();
        let archive = Command::new("/usr/bin/tar")
            .current_dir(&dir).args(["-czf", "-", "--", "Rove-0.1.5-linux-x64"]).output().unwrap();
        assert!(archive.status.success());
        let mut release = Release {
            version: "0.1.5-canary.50.2".into(),
            asset: String::new(),
            entry: "Rove-0.1.5-linux-x64/rove".into(),
            checksum: "00".repeat(32),
        };
        assert!(unpack(&archive.stdout, &release).is_err());
        release.checksum = format!("{:x}", Sha256::digest(&archive.stdout));
        assert_eq!(unpack(&archive.stdout, &release).unwrap(), template);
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
