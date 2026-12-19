//! One SQLite/WebView2 owner per profile. Shell launches deliver bounded URL
//! messages to the existing process through a local Windows named pipe.
use std::{
    fs::{File, OpenOptions},
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{GetLastError, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
            PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
        },
    },
};
use windows_sys::Win32::{
    Foundation::{ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
    System::Threading::{OpenProcess, WaitForSingleObject, CREATE_NO_WINDOW, PROCESS_SYNCHRONIZE},
};
const MAX_MESSAGE: usize = 65536;
const RESTART_AFTER: &str = "--restart-after";

pub fn restart() -> io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg(RESTART_AFTER)
        .arg(std::process::id().to_string())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}

pub fn startup_urls() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1).peekable();
    if crate::inprivate::enabled() { args.next(); }
    if !args.peek().is_some_and(|arg| arg == RESTART_AFTER) {
        return Ok(urls(args)?);
    }
    args.next();
    let pid = args
        .next()
        .and_then(|arg| arg.to_str()?.parse::<u32>().ok())
        .filter(|&pid| pid != 0 && pid != std::process::id())
        .ok_or("重启参数无效")?;
    if args.next().is_some() {
        return Err("重启参数无效".into());
    }
    // Wait before claiming the profile, so the child cannot hand off to its parent.
    wait_for_exit(pid)?;
    Ok(Vec::new())
}

pub fn wait_for_exit(pid: u32) -> io::Result<()> {
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        let error = io::Error::last_os_error();
        // The browser can finish shutdown before the child opens the handle.
        return if pid != 0 && error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
            Ok(())
        } else {
            Err(error)
        };
    }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    if unsafe { WaitForSingleObject(handle.as_raw_handle(), 45_000) } == WAIT_OBJECT_0 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "等待 Rove 退出超时",
        ))
    }
}

fn html_url(raw: &str) -> Option<String> {
    let url = if let Some(url) = crate::model::local_file(raw) {
        url
    } else {
        // Resolve relative paths before handing off to the profile owner.
        let path = Path::new(raw);
        if raw.starts_with('-') || (!path.is_absolute() && raw.contains(':')) {
            return None;
        }
        let url = url::Url::from_file_path(std::path::absolute(path).ok()?).ok()?;
        crate::model::local_file(url.as_str())?
    };
    let path = url.to_file_path().ok()?;
    let ext = path.extension()?;
    if !(ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
        || path.to_str()?.chars().skip(2).any(|c| c == ':')
        || !path.is_file()
    {
        return None;
    }
    Some(url.into())
}

pub fn urls(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Vec<String>, String> {
    let mut urls = vec![];
    for arg in args {
        if arg == "--" {
            continue;
        }
        let raw = arg.to_str().ok_or("链接编码无效")?;
        if raw.chars().any(char::is_control) {
            return Err("链接包含无效字符".into());
        }
        urls.push(
            crate::import::web_url(raw)
                .or_else(|| html_url(raw))
                .ok_or("请提供 HTTP、HTTPS 链接或本地 HTML 文件")?,
        );
        if urls.len() > 16 {
            return Err("一次最多打开 16 个链接".into());
        }
    }
    if serde_json::to_vec(&urls)
        .map_err(|_| "无法编码启动链接")?
        .len()
        > MAX_MESSAGE
    {
        return Err("启动链接过长".into());
    }
    Ok(urls)
}
fn decode(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() > MAX_MESSAGE {
        return None;
    }
    let raw: Vec<String> = serde_json::from_slice(bytes).ok()?;
    urls(raw.into_iter().map(Into::into)).ok()
}
pub struct Instance {
    pipe: Option<File>,
    name: String,
    stopped: Arc<AtomicBool>,
}
impl Instance {
    pub fn claim(data: &Path, urls: &[String]) -> std::io::Result<Option<Self>> {
        // Canonicalize before hashing, including callers using relative paths.
        std::fs::create_dir_all(data)?;
        let canonical = std::fs::canonicalize(data)?
            .to_string_lossy()
            .to_lowercase();
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        canonical.hash(&mut hash);
        let name = format!("\\\\.\\pipe\\Rove-{:x}", hash.finish());
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(&name),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                MAX_MESSAGE as u32,
                MAX_MESSAGE as u32,
                0,
                None,
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            let pipe = unsafe { File::from_raw_handle(handle.0) };
            return Ok(Some(Self {
                pipe: Some(pipe),
                name,
                stopped: Arc::new(AtomicBool::new(false)),
            }));
        }
        let payload = serde_json::to_vec(urls)?;
        let start = Instant::now();
        loop {
            match OpenOptions::new().write(true).open(&name) {
                Ok(mut pipe) => {
                    pipe.write_all(&payload)?;
                    return Ok(None);
                }
                Err(error) if start.elapsed() >= Duration::from_secs(10) => {
                    return Err(std::io::Error::new(
                        error.kind(),
                        "已有 Rove 进程未响应，请稍后重试",
                    ))
                }
                Err(_) => {
                    unsafe {
                        let _ = WaitNamedPipeW(&HSTRING::from(&name), 100);
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
    pub fn listen(&mut self, receive: impl Fn(Vec<String>) + Send + 'static) {
        let Some(mut pipe) = self.pipe.take() else {
            return;
        };
        let stopped = self.stopped.clone();
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                let handle = HANDLE(pipe.as_raw_handle());
                let connected = unsafe {
                    ConnectNamedPipe(handle, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if connected {
                    let mut bytes = vec![0; MAX_MESSAGE + 1];
                    if let Ok(len) = pipe.read(&mut bytes) {
                        if let Some(urls) = decode(&bytes[..len]) {
                            if !stopped.load(Ordering::Acquire) {
                                receive(urls);
                            }
                        }
                    }
                }
                unsafe {
                    let _ = DisconnectNamedPipe(handle);
                }
            }
        });
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        if self.pipe.is_none() {
            if let Ok(mut pipe) = OpenOptions::new().write(true).open(&self.name) {
                let _ = pipe.write_all(b"[]");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_shell_arguments_and_bounded_messages() {
        assert_eq!(
            urls(["--".into(), "https://example.com/a?q=1&b=中文".into()])
                .unwrap()
                .len(),
            1
        );
        for raw in [
            "javascript:alert(1)",
            "file:///c:/secret",
            "--proxy-server=evil",
            "https://user:pass@example.com",
            "https://example.com/\nsecret",
        ] {
            assert!(urls([raw.into()]).is_err());
        }
        assert!(urls(std::iter::repeat_n("https://example.com".into(), 17)).is_err());
        assert!(decode(b"[\"file:///c:/secret\"]").is_none());
        assert!(decode(&vec![b' '; MAX_MESSAGE + 1]).is_none());
    }
    #[test]
    fn accepts_local_html_paths_and_revalidates_file_urls() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let page = dir.join("页面 #100%.HTML");
        std::fs::write(&page, "").unwrap();
        let target = url::Url::from_file_path(&page).unwrap().to_string();
        let links = urls([page.into_os_string()]).unwrap();
        assert_eq!(links, [target]);
        assert_eq!(decode(&serde_json::to_vec(&links).unwrap()), Some(links));
        let other = dir.join("page.html.txt");
        std::fs::write(&other, "").unwrap();
        assert!(urls([other.into_os_string()]).is_err());
        for raw in [
            r"\\server\share\a.html",
            "file://server/share/a.html",
            "javascript:a.html",
        ] {
            assert!(urls([raw.into()]).is_err());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn forwards_unicode_urls_and_activation_to_profile_owner() {
        let path = std::env::temp_dir().join(format!("rove-instance-{}", uuid::Uuid::new_v4()));
        let mut primary = Instance::claim(&path, &[]).unwrap().unwrap();
        let (send, receive) = std::sync::mpsc::channel();
        primary.listen(move |urls| {
            let _ = send.send(urls);
        });
        let links = urls(["https://example.com/文档?q=a&b=2".into()]).unwrap();
        assert!(Instance::claim(&path, &links).unwrap().is_none());
        assert_eq!(receive.recv_timeout(Duration::from_secs(3)).unwrap(), links);
        assert!(Instance::claim(&path, &[]).unwrap().is_none());
        assert!(receive
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .is_empty());
        drop(primary);
        std::fs::remove_dir_all(path).unwrap();
    }
}
