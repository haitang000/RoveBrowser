//! Render navigation failures in place, keeping the failed URL and native history.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webview2_com::{
    take_pwstr, ContentLoadingEventHandler, ExecuteScriptCompletedHandler,
    Microsoft::Web::WebView2::Win32::*, NavigationCompletedEventHandler,
    NavigationStartingEventHandler,
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

#[derive(Default)]
pub struct ErrorPage {
    navigation: Cell<u64>,
    url: RefCell<String>,
    failed: Cell<bool>,
    dark: Cell<bool>,
    english: Cell<bool>,
    description: Cell<Option<Description>>,
}

impl ErrorPage {
    pub fn is_failed(&self) -> bool {
        self.failed.get()
    }

    pub fn set_theme(&self, view: &WebView, dark: bool) {
        self.dark.set(dark);
        if self.is_failed() {
            let _ = view.evaluate_script(&format!(
                "if (location.protocol === 'chrome-error:') document.documentElement.dataset.theme = '{}'", if dark { "dark" } else { "light" }
            ));
        }
    }

    pub fn set_language(&self, view: &WebView, language: &str) {
        let english = language == "en";
        if self.english.replace(english) == english || !self.is_failed() {
            return;
        }
        if let Some(description) = self.description.get() {
            let text = text_script(english, description);
            let _ = view.evaluate_script(&format!(
                "if (location.protocol === 'chrome-error:' && document.getElementById('retry')) {{{text}}}"
            ));
        }
    }
}

#[derive(Clone, Copy)]
struct Description(&'static str, &'static str);

fn text_script(english: bool, Description(chinese, english_description): Description) -> String {
    let (language, heading, description, retry) = if english {
        ("en", "This page could not be opened", english_description, "Reload")
    } else {
        ("zh-CN", "无法打开网页", chinese, "重新加载")
    };
    let text = serde_json::json!({
        "language": language, "heading": heading, "description": description, "retry": retry,
    });
    format!(
        r#"const text = {text};
        document.documentElement.lang = text.language;
        document.title = document.getElementById('heading').textContent = text.heading;
        document.getElementById('description').textContent = text.description;
        document.getElementById('retry').textContent = text.retry;"#
    )
}

pub fn install(view: &WebView, dark: bool, language: &str) -> windows::core::Result<Rc<ErrorPage>> {
    let state = Rc::new(ErrorPage::default());
    state.dark.set(dark);
    state.english.set(language == "en");
    let starting_state = state.clone();
    let content_state = state.clone();
    let completed_state = state.clone();
    let starting = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        if let Some(args) = args {
            unsafe {
                let mut canceled = BOOL::default();
                args.Cancel(&mut canceled)?;
                if canceled.as_bool() {
                    return Ok(());
                }
                let mut id = 0;
                args.NavigationId(&mut id)?;
                let mut uri = PWSTR::null();
                args.Uri(&mut uri)?;
                starting_state.navigation.set(id);
                *starting_state.url.borrow_mut() = take_pwstr(uri);
                starting_state.failed.set(false);
                starting_state.description.set(None);
            }
        }
        Ok(())
    }));
    let content_loading = ContentLoadingEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else { return Ok(()) };
        unsafe {
            let mut id = 0;
            args.NavigationId(&mut id)?;
            if id == content_state.navigation.get()
                && crate::model::is_web(&content_state.url.borrow())
            {
                // A website can supply its own document for the same HTTP status.
                let mut error_page = BOOL::default();
                args.IsErrorPage(&mut error_page)?;
                content_state.failed.set(error_page.as_bool());
            }
        }
        Ok(())
    }));
    let completed = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
        let (Some(sender), Some(args)) = (sender, args) else {
            return Ok(());
        };
        unsafe {
            let mut id = 0;
            args.NavigationId(&mut id)?;
            if id != completed_state.navigation.get() || !completed_state.is_failed() {
                return Ok(());
            }
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
            args.WebErrorStatus(&mut status)?;
            if status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                return Ok(());
            }
            let mut http_status = 0;
            if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                let _ = args.HttpStatusCode(&mut http_status);
            }
            let (description, code) = match http_status {
                404 => (
                    Description("找不到这个网页，请检查网址后重试。", "This page could not be found. Check the address and try again."),
                    format!("HTTP {http_status}"),
                ),
                400..=499 => (
                    Description("网站无法处理此请求，请检查网址后重试。", "The site could not process the request. Check the address and try again."),
                    format!("HTTP {http_status}"),
                ),
                500..=599 => (
                    Description("网站服务器暂时无法处理请求，请稍后重试。", "The server could not process the request. Try again later."),
                    format!("HTTP {http_status}"),
                ),
                _ => {
                    let (description, code) = error_message(status);
                    (description, code.to_owned())
                }
            };
            completed_state.description.set(Some(description));
            let data = serde_json::json!({
                "url": &*completed_state.url.borrow(), "code": code,
                "theme": if completed_state.dark.get() { "dark" } else { "light" },
            });
            let html = serde_json::to_string(include_str!("error-page.html")).unwrap();
            let text = text_script(completed_state.english.get(), description);
            let script = format!(
                r#"(() => {{
                if (location.protocol !== 'chrome-error:') return false;
                const data = {data};
                document.open(); document.write({html}); document.close();
                document.documentElement.dataset.theme = data.theme;
                {text}
                document.getElementById('address').textContent = data.url;
                document.getElementById('code').textContent = data.code;
                document.getElementById('retry').addEventListener('click', () => location.reload());
                return true;
            }})()"#
            );
            let handler = ExecuteScriptCompletedHandler::create(Box::new(|result, _| result));
            sender.ExecuteScript(&HSTRING::from(script), &handler)?;
        }
        Ok(())
    }));
    unsafe {
        let core = view.webview();
        core.Settings()?.SetIsBuiltInErrorPageEnabled(false)?;
        let mut token = 0;
        core.add_NavigationStarting(&starting, &mut token)?;
        core.add_ContentLoading(&content_loading, &mut token)?;
        core.add_NavigationCompleted(&completed, &mut token)?;
    }
    Ok(state)
}

fn error_message(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> (Description, &'static str) {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => (
            Description("找不到这个网站，请检查网址后重试。", "This site could not be found. Check the address and try again."),
            "HOST_NAME_NOT_RESOLVED",
        ),
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => {
            (Description("网络连接已断开，请检查网络后重试。", "You’re offline. Check your connection and try again."), "DISCONNECTED")
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => (Description("网站响应时间过长，请稍后重试。", "The site took too long to respond. Try again later."), "TIMEOUT"),
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => (
            Description("无法连接到这个网站，请检查网络或稍后重试。", "Could not connect to this site. Check your connection or try again later."),
            "CANNOT_CONNECT",
        ),
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => {
            (Description("与网站的连接已中断，请重新加载。", "The connection was interrupted. Reload the page to try again."), "CONNECTION_INTERRUPTED")
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => (
            Description("网站的安全证书有问题，无法建立安全连接。", "A problem with the site’s certificate prevented a secure connection."),
            "CERTIFICATE_ERROR",
        ),
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => {
            (Description("网站重定向失败，请稍后重试。", "The site could not redirect you. Try again later."), "REDIRECT_FAILED")
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_VALID_AUTHENTICATION_CREDENTIALS_REQUIRED => (
            Description("网站需要身份验证，请检查登录信息后重试。", "The site requires authentication. Check your sign-in details and try again."),
            "AUTHENTICATION_REQUIRED",
        ),
        COREWEBVIEW2_WEB_ERROR_STATUS_VALID_PROXY_AUTHENTICATION_REQUIRED => (
            Description("代理服务器需要身份验证，请检查代理设置后重试。", "The proxy server requires authentication. Check your proxy settings and try again."),
            "PROXY_AUTHENTICATION_REQUIRED",
        ),
        _ => (Description("网页暂时无法加载，请稍后重试。", "The page could not be loaded. Try again later."), "LOAD_FAILED"),
    }
}
