//! All stdio helpers for one Rove installation share a manual-reset event.
//! Holding it signaled through installation also rejects client reconnects.
use sha2::{Digest, Sha256};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    thread,
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE},
};

fn event(exe: &Path) -> io::Result<OwnedHandle> {
    let path = exe.canonicalize()?;
    let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
    let name: Vec<_> = format!("Global\\Rove.McpShutdown.{key:x}\0")
        .encode_utf16()
        .collect();
    let handle = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

pub fn signal(exe: &Path) -> io::Result<OwnedHandle> {
    let handle = event(exe)?;
    if unsafe { SetEvent(handle.as_raw_handle()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(handle)
}

pub fn watch() -> io::Result<bool> {
    let handle = event(&std::env::current_exe()?)?;
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
        WAIT_OBJECT_0 => return Ok(false),
        WAIT_TIMEOUT => (),
        _ => return Err(io::Error::last_os_error()),
    }
    // The client owns stdin and can leave it blocked indefinitely. Only the
    // stateless --mcp process runs this watcher, never the browser.
    thread::Builder::new().spawn(move || {
        if unsafe { WaitForSingleObject(handle.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
            std::process::exit(0);
        }
    })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shutdown_reaches_all_helpers_and_blocks_reconnects_only_for_this_install() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::fs::create_dir(&dir).unwrap();
        let exe = dir.join("Rove.exe");
        let other = dir.join("Other.exe");
        std::fs::write(&exe, []).unwrap();
        std::fs::write(&other, []).unwrap();
        let first = event(&exe).unwrap();
        let second = event(&exe).unwrap();
        let unrelated = event(&other).unwrap();
        let state = |h: &OwnedHandle| unsafe { WaitForSingleObject(h.as_raw_handle(), 0) };
        assert_eq!(state(&first), WAIT_TIMEOUT);
        let guard = signal(&exe).unwrap();
        assert_eq!(state(&first), WAIT_OBJECT_0);
        assert_eq!(state(&second), WAIT_OBJECT_0);
        assert_eq!(state(&unrelated), WAIT_TIMEOUT);
        drop((first, second));
        assert_eq!(state(&event(&exe).unwrap()), WAIT_OBJECT_0);
        drop(guard);
        assert_eq!(state(&event(&exe).unwrap()), WAIT_TIMEOUT);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
