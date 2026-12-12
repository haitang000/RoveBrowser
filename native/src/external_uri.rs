//! External links are one-shot requests. Never use them as tab or history URLs.
use url::Url;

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

fn prompt(url: &Url, language: &str) -> String {
    let scheme = url.scheme();
    match language {
        "en" => format!("Allow this page to open an external app for {scheme}: links?"),
        "zh-TW" => format!("允許此網頁使用外部應用程式開啟 {scheme}: 連結嗎？"),
        _ => format!("允许此网页调用外部应用打开 {scheme}: 链接吗？"),
    }
}

#[cfg(windows)]
pub fn confirm(
    owner: windows::Win32::Foundation::HWND,
    url: &Url,
    language: &str,
) -> windows::core::Result<()> {
    use windows::{
        core::{w, HSTRING},
        Foundation::Uri,
        System::Launcher,
        Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO,
        },
    };
    let message = HSTRING::from(prompt(url, language));
    let answer = unsafe {
        MessageBoxW(
            Some(owner),
            &message,
            w!("Rove"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    if answer == IDYES {
        let uri = Uri::CreateUri(&HSTRING::from(url.as_str()))?;
        Launcher::LaunchUriAsync(&uri)?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn confirm(owner: &gtk::Window, url: Url, language: &str, on_error: impl Fn(String) + 'static) {
    use gtk::{gio, prelude::*};
    let Some(app) = gio::AppInfo::default_for_uri_scheme(url.scheme()) else {
        let scheme = url.scheme();
        on_error(match language {
            "en" => format!("No app is registered for {scheme}: links."),
            "zh-TW" => format!("找不到可開啟 {scheme}: 連結的應用程式。"),
            _ => format!("找不到可打开 {scheme}: 链接的应用。"),
        });
        return;
    };
    let dialog = gtk::MessageDialog::builder()
        .title("Rove")
        .transient_for(owner)
        .destroy_with_parent(true)
        .modal(true)
        .message_type(gtk::MessageType::Question)
        .text(prompt(&url, language))
        .secondary_text(app.display_name())
        .buttons(gtk::ButtonsType::YesNo)
        .build();
    dialog.set_default_response(gtk::ResponseType::No);
    dialog.connect_response(move |dialog, response| {
        dialog.close();
        if response == gtk::ResponseType::Yes {
            if let Err(error) = app.launch_uris(&[url.as_str()], None::<&gio::AppLaunchContext>) {
                on_error(error.to_string());
            }
        }
    });
    dialog.show();
}

#[cfg(test)]
mod tests {
    use super::*;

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
