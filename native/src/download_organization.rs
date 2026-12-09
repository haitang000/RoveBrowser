//! Choose a download destination without depending on the WebView2 host.
use std::{ffi::OsStr, fs, path::{Path, PathBuf}};

fn category(filename: &Path) -> Option<&'static str> {
    let ext = filename.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "tiff" | "ico" | "avif" | "heic" => "Images",
        "pdf" | "txt" | "md" | "rtf" | "doc" | "docx" | "odt" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" | "epub" => "Documents",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" => "Archives",
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "opus" => "Audio",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" => "Videos",
        _ => return None,
    })
}

fn category_folder(base: &Path, name: &str) -> Option<PathBuf> {
    let canonical_base = base.canonicalize().ok()?;
    let folder = base.join(name);
    if !folder.exists() {
        if let Err(error) = fs::create_dir(&folder) {
            if error.kind() != std::io::ErrorKind::AlreadyExists { return None; }
        }
    }
    // Do not redirect downloads through a pre-existing symlink or junction
    // to somewhere outside the download root.
    if !folder.is_dir() || folder.canonicalize().ok()? != canonical_base.join(name) {
        return None;
    }
    Some(folder)
}

/// None lets WebView2 keep its own path. An invalid explicitly configured
/// root cancels the download, as it did before the experiment existed.
pub(crate) fn destination(
    suggested: &Path,
    configured: Option<&Path>,
    organize: bool,
) -> Result<Option<PathBuf>, ()> {
    if configured.is_some_and(|root| !root.is_dir()) {
        return Err(());
    }
    let base = configured.or_else(|| suggested.parent().filter(|path| path.is_absolute()));
    let categorized = if organize {
        base.zip(category(suggested)).and_then(|(root, name)| category_folder(root, name))
    } else {
        None
    };
    let Some(folder) = categorized.as_deref().or(configured) else {
        return Ok(None);
    };
    let filename = suggested.file_name().unwrap_or(OsStr::new("download"));
    let mut destination = folder.join(filename);
    let stem = suggested.file_stem().unwrap_or(filename).to_string_lossy();
    let ext = suggested.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut index = 1;
    while destination.exists() {
        destination = folder.join(format!("{stem} ({index}){ext}"));
        index += 1;
    }
    Ok(Some(destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_by_final_extension_without_case_sensitivity() {
        for (file, expected) in [
            ("photo.JPG", Some("Images")),
            ("report.PDF", Some("Documents")),
            ("store.tar.gz", Some("Archives")),
            ("track.ogg", Some("Audio")),
            ("clip.webm", Some("Videos")),
            ("photo.png.exe", None),
            ("README", None),
        ] {
            assert_eq!(category(Path::new(file)), expected, "{file}");
        }
    }

    #[test]
    fn keeps_existing_paths_when_disabled_and_falls_back_on_failure() {
        let root = std::env::temp_dir().join(format!("rove-download-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&root).unwrap();
        let file = root.join("file.pdf");
        assert_eq!(destination(&file, None, false), Ok(None));
        assert_eq!(destination(&file, Some(&root), false), Ok(Some(file.clone())));
        let folder = root.join("Documents");
        assert!(!folder.exists());
        let classified = folder.join("file.pdf");
        assert_eq!(destination(&file, None, true), Ok(Some(classified.clone())));
        fs::write(classified, b"existing").unwrap();
        assert_eq!(destination(&file, Some(&root), true), Ok(Some(folder.join("file (1).pdf"))));
        let unknown = root.join("file.exe");
        assert_eq!(destination(&unknown, None, true), Ok(None));
        assert_eq!(destination(&unknown, Some(&root), true), Ok(Some(unknown)));
        fs::write(root.join("Images"), b"not a directory").unwrap();
        let image = root.join("file.png");
        assert_eq!(destination(&image, None, true), Ok(None));
        assert_eq!(destination(&image, Some(&root), true), Ok(Some(image)));
        assert_eq!(destination(&file, Some(&root.join("missing")), true), Err(()));
        fs::remove_dir_all(root).unwrap();
    }
}
