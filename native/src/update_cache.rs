//! Keep one package across restarts. Callers verify against the current feed
//! before accepting cached bytes, just as they do for a network response.
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

fn path(key: &str) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let dirs = directories::ProjectDirs::from("", "Era", "EraBrowser")?;
    #[cfg(windows)]
    let dirs = directories::ProjectDirs::from("com", "Rove", "Rove")?;
    if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
        return None;
    }
    Some(dirs.cache_dir().join("updates").join(key))
}

pub fn open(key: &str, limit: u64) -> Option<impl Read> {
    open_at(&path(key)?, limit)
}

fn open_at(path: &Path, limit: u64) -> Option<impl Read> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return None;
    }
    Some(File::open(path).ok()?.take(limit))
}

pub fn store(key: &str, write: impl FnOnce(&mut File) -> io::Result<()>) {
    if let Some(path) = path(key) {
        let _ = store_at(&path, write);
    }
}

fn store_at(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut file = File::create_new(&tmp)?;
    let result = write(&mut file);
    drop(file);
    if let Err(err) = result {
        let _ = fs::remove_file(tmp);
        return Err(err);
    }
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path)?;
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(tmp);
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn interrupted_write_keeps_previous_package() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = dir.join("package");
        store_at(&path, |file| file.write_all(b"first")).unwrap();
        assert!(store_at(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("interrupted"))
        }).is_err());
        assert!(open_at(&path, 4).is_none());
        assert_eq!(fs::read(&path).unwrap(), b"first");
        store_at(&path, |file| file.write_all(b"next")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"next");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
