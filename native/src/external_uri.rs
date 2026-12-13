//! External links are one-shot requests. Never use them as tab or history URLs.
use url::Url;
use crate::model::Rect;
use serde_json::{json, Value};
use std::{sync::{Arc, Weak, atomic::{AtomicU64, Ordering}}, time::Duration};

pub fn request(input: &str, user_gesture: bool) -> Option<Url> {
    if !user_gesture || input.chars().any(char::is_control) || input.contains("%00") {
        return None;
    }
    let url = Url::parse(input).ok()?;
    let scheme = url.scheme();
    if !(2..=64).contains(&scheme.len())
        || matches!(
            scheme,
            "http"
                | "https"
                | "ftp"
                | "ws"
                | "wss"
                | "file"
                | "filesystem"
                | "data"
                | "javascript"
                | "vbscript"
                | "blob"
                | "about"
                | "view-source"
                | "devtools"
                | "chrome"
                | "chrome-extension"
                | "chrome-untrusted"
                | "edge"
                | "era"
                | "rove"
                | "shell"
                | "resource"
                | "ms-msdt"
                | "search"
                | "search-ms"
        )
    {
        return None;
    }
    Some(url)
}

/// Bind a one-shot approval to the requesting top-level document, not to an
/// address or tab ID that a replacement document could inherit.
#[derive(Default)]
pub struct Document(Arc<AtomicU64>);

impl Document {
    pub fn changed(&self) { self.0.fetch_add(1, Ordering::Relaxed); }
    #[cfg(target_os = "windows")]
    pub(crate) fn generation(&self) -> u64 { self.0.load(Ordering::Relaxed) }
}

pub struct Request {
    pub id: String,
    pub tab: String,
    pub url: Url,
    source: Option<String>,
    document: Weak<AtomicU64>,
    generation: u64,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ExternalAppRequest").field("tab", &self.tab).finish_non_exhaustive()
    }
}

pub const CONFIRM_DELAY: Duration = Duration::from_millis(500);

impl Request {
    pub fn new(tab: String, url: Url, source: &str, document: &Document) -> Self {
        let source = Url::parse(source).ok().filter(|url| matches!(url.scheme(), "http" | "https"))
            .map(|url| url.origin().ascii_serialization());
        Self {
            id: uuid::Uuid::new_v4().to_string(), tab, url, source,
            document: Arc::downgrade(&document.0), generation: document.0.load(Ordering::Relaxed),
        }
    }

    pub fn live(&self) -> bool {
        self.document.upgrade().is_some_and(|generation| generation.load(Ordering::Relaxed) == self.generation)
    }

    pub fn prompt(&self, rect: Rect, app: Option<&str>) -> Value {
        json!({
            "id": self.id,
            "external": {"scheme": self.url.scheme(), "source": self.source, "app": app},
            "pane": {"x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height},
        })
    }
}

#[cfg(windows)]
pub fn handler_name(scheme: &str) -> Option<String> {
    use windows::{
        core::{HSTRING, PWSTR},
        Win32::UI::Shell::{AssocQueryStringW, ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME},
    };
    let mut buffer = [0u16; 1024];
    let mut size = buffer.len() as u32;
    unsafe {
        AssocQueryStringW(ASSOCF_IS_PROTOCOL, ASSOCSTR_FRIENDLYAPPNAME,
            &HSTRING::from(scheme), None, Some(PWSTR(buffer.as_mut_ptr())), &mut size)
            .ok().ok()?;
    }
    let len = buffer.iter().position(|&ch| ch == 0)?;
    let name = String::from_utf16(&buffer[..len]).ok()?;
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(windows)]
pub fn launch(url: &Url) -> windows::core::Result<()> {
    use windows::{core::HSTRING, Foundation::Uri, System::Launcher};
    let uri = Uri::CreateUri(&HSTRING::from(url.as_str()))?;
    Launcher::LaunchUriAsync(&uri)?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn no_handler(scheme: &str, language: &str) -> String {
    match language {
        "en" => format!("No app is registered for {scheme}: links."),
        "zh-TW" => format!("找不到可開啟 {scheme}: 連結的應用程式。"),
        _ => format!("找不到可打开 {scheme}: 链接的应用。"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_is_document_bound_and_shows_only_origin_and_scheme() {
        let document = Document::default();
        let request = Request::new(
            "tab".into(), Url::parse("my-app://private?token=secret").unwrap(),
            "https://example.org/private?token=secret", &document,
        );
        let prompt = request.prompt(Rect::default(), None);
        assert_eq!(prompt["external"]["scheme"], "my-app");
        assert_eq!(prompt["external"]["source"], "https://example.org");
        assert!(!prompt.to_string().contains("secret"));
        assert!(request.live());
        document.changed();
        assert!(!request.live());
        let request = Request::new("tab".into(), request.url, "file:///private", &document);
        assert!(request.prompt(Rect::default(), None)["external"]["source"].is_null());
        drop(document);
        assert!(!request.live());
    }

    #[test]
    fn only_explicit_app_links_are_forwarded() {
        for link in [
            "mailto:a@example.org?subject=A%20B",
            "tel:+123",
            "my-app://open/a?b=1#c",
        ] {
            assert_eq!(request(link, true).unwrap().as_str(), link);
            assert!(request(link, false).is_none());
        }
        for link in [
            "https://example.org",
            "file:///C:/test",
            "C:\\test",
            "about:blank",
            "JaVaScript:alert(1)",
            "data:text/html,x",
            "blob:https://example.org/id",
            "era://ui",
            "chrome-extension://abc",
            "shell:AppsFolder",
            "search-ms:test",
            "app:test%00",
            "app:test\n",
            "relative",
        ] {
            assert!(request(link, true).is_none(), "{link}");
        }
    }
}
