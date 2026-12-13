//! Behavioral port of Zigzag Web/Reader.swift (79437afc), Zigao Wang, Apache-2.0.
//! Extract in a named isolated world; render only sanitized markup, with scripts off.
use serde::{Deserialize, Serialize};
use serde_json::json;
#[cfg(windows)]
use serde_json::Value;
use std::collections::HashSet;
#[cfg(windows)]
use std::rc::Rc;
#[cfg(windows)]
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub size: u8,
    pub face: String,
    pub theme: String,
    pub width: String,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            size: 20,
            face: "serif".into(),
            theme: "auto".into(),
            width: "medium".into(),
        }
    }
}
impl Preferences {
    pub fn valid(&self) -> bool {
        (14..=32).contains(&self.size)
            && matches!(self.face.as_str(), "serif" | "sans")
            && matches!(self.theme.as_str(), "auto" | "light" | "sepia" | "dark")
            && matches!(self.width.as_str(), "narrow" | "medium" | "wide")
    }
    fn measure(&self) -> &str {
        match self.width.as_str() {
            "narrow" => "29em",
            "wide" => "40em",
            _ => "34em",
        }
    }
    pub fn script(&self) -> String {
        format!("(()=>{{const theme={};const face={};const size={};const measure={};{}\n}})()",
            json!(self.theme), json!(self.face), json!(format!("{}px", self.size)), json!(self.measure()), include_str!("reader/preferences.js"))
    }
    pub fn step(&mut self, action: &str) {
        self.size = match action {
            "reset" => 20,
            "out" => self.size.saturating_sub(2).max(14),
            _ => self.size.saturating_add(2).min(32),
        };
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Article {
    pub title: String,
    pub byline: String,
    pub site: String,
    #[serde(default)]
    pub site_title: String,
    pub content: String,
    pub length: usize,
    pub lang: String,
    #[serde(default)]
    pub sample: String,
    #[serde(default)]
    pub published: String,
    pub url: String,
}

#[cfg(windows)]
fn evaluate(core: &ICoreWebView2, expression: String, reply: crate::web_script::Reply) {
    crate::web_script::evaluate(core, "Rove Reader", expression, || true, reply);
}

#[cfg(windows)]
pub fn probe(core: &ICoreWebView2, url: &str, report: impl Fn(bool) + 'static) {
    let script = format!("(()=>{{if(location.href!=={})return false;{};const available=isProbablyReaderable(document,{{minScore:10,minContentLength:100}});if(available){{if(typeof window.__roveReader?.take!=='function'){{{}\n{}\n}}window.__roveReader.prepare();}}return available;}})()", json!(url), include_str!("reader/Readability-readerable.js"), include_str!("reader/Readability.js"), include_str!("reader/extract.js"));
    evaluate(
        core,
        script,
        Rc::new(move |value| report(value == Some(Value::Bool(true)))),
    );
}

#[cfg(windows)]
pub fn extract(core: &ICoreWebView2, url: &str, report: impl Fn(Option<Article>) + 'static) {
    let script = format!("(()=>{{if(location.href!=={})return null;if(typeof window.__roveReader?.take!=='function'){{{}\n{}\n}}return window.__roveReader.take();}})()", json!(url), include_str!("reader/Readability.js"), include_str!("reader/extract.js"));
    evaluate(
        core,
        script,
        Rc::new(move |value| {
            report(
                value
                    .and_then(|v| {
                        v.as_str()
                            .and_then(|s| serde_json::from_str::<Article>(s).ok())
                    })
                    .filter(|a| a.length >= 100 && !a.content.is_empty()),
            )
        }),
    );
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn author(byline: &str, site: &str) -> String {
    let name = byline.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = if name.to_lowercase().starts_with("by ") {
        &name[3..]
    } else {
        name.strip_prefix("作者").unwrap_or(&name)
    };
    let name = name.trim_matches(|c: char| c.is_whitespace() || "|-–—·•,:：/".contains(c));
    if name.chars().count() > 60
        || name.eq_ignore_ascii_case(site)
        || name.to_lowercase().contains("contributors")
        || name.to_lowercase().contains("http")
        || name.contains(['@', '/'])
    {
        String::new()
    } else {
        name.into()
    }
}
fn title(article: &Article, author: &str) -> String {
    let title = article.title.trim();
    for separator in [" - ", " | ", " – ", " — ", " · ", " :: ", "_"] {
        if let Some((head, tail)) = title.rsplit_once(separator) {
            let tail = tail.trim().to_lowercase();
            let site = [&article.site, &article.site_title].iter().any(|s| {
                let s = s.trim().to_lowercase();
                !s.is_empty() && (tail == s || s.chars().count() >= 4 && tail.contains(&s))
            });
            if head.trim().chars().count() >= 2
                && (site
                    || author.chars().count() >= 2
                        && tail.contains(&author.to_lowercase())
                        && tail.chars().count() > author.chars().count())
            {
                return head.trim().into();
            }
        }
    }
    title.into()
}
pub(crate) fn language(declared: &str, sample: &str) -> String {
    let (mut letters, mut han, mut kana, mut hangul) = (0, 0, 0, 0);
    for c in sample.chars().filter(|c| c.is_alphabetic()) {
        letters += 1;
        match c as u32 {
            0x3040..=0x30ff => kana += 1,
            0xac00..=0xd7af | 0x1100..=0x11ff => hangul += 1,
            0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff => han += 1,
            _ => {}
        }
    }
    if letters >= 20 {
        if kana * 10 > letters {
            return "ja".into();
        }
        if hangul * 3 > letters {
            return "ko".into();
        }
        if han * 3 > letters && !declared.starts_with("zh") && !declared.starts_with("ja") {
            return "zh".into();
        }
    }
    declared.into()
}

pub fn html(article: &Article, preferences: &Preferences, interface_language: &str) -> String {
    // Readability is an extractor, not a sanitizer. Strip executable content,
    // event attributes, forms and embedded documents before crossing origins.
    let content = ammonia::Builder::default()
        .url_schemes(HashSet::from(["http", "https"]))
        .url_relative(ammonia::UrlRelative::RewriteWithBase(
            url::Url::parse(&article.url).expect("validated article URL"),
        ))
        .add_tags([
            "figure",
            "figcaption",
            "picture",
            "source",
            "details",
            "summary",
        ])
        .add_tag_attributes("img", ["class", "width", "height"])
        .clean(&article.content)
        .to_string();
    let author = author(&article.byline, &article.site);
    let title = escape(&title(article, &author));
    let lang = escape(&language(&article.lang, &article.sample));
    let date = escape(&article.published);
    let site = escape(&article.site);
    let (link_lang, original) = if interface_language == "en" {
        ("en", format!("Read the original on {site}"))
    } else {
        ("zh-CN", format!("在 {site} 阅读原文"))
    };
    let byline = if author.is_empty() && date.is_empty() {
        String::new()
    } else {
        format!(
            "<p class=\"byline\"><span class=\"author\">{}</span><time>{date}</time></p>",
            escape(&author)
        )
    };
    format!(
        r#"<!doctype html><html lang="{lang}" data-reader-phase="loading" data-theme="{}" data-face="{}" style="--size:{}px;--measure:{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src http: https: data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><meta name="referrer" content="no-referrer"><title>{title}</title><style>{}</style></head><body><main><header><p class="site">{site}</p><h1 class="title">{title}</h1>{byline}</header><article>{content}</article><footer class="end"><a lang="{link_lang}" href="{}">{original}</a></footer></main></body></html>"#,
        preferences.theme,
        preferences.face,
        preferences.size,
        preferences.measure(),
        include_str!("reader/reader.css"),
        escape(&article.url)
    )
}

/// Trusted host code only: the document still has scripts disabled and no IPC.
pub fn animation_settings(settings: &crate::settings::Settings) -> String {
    let enabled = |id| settings.animation_enabled(id);
    format!(
        "Object.assign(document.documentElement.dataset, {{readerFade:{}, readerRevealEnabled:{}, readerImages:{}, readerStyle:{}}});",
        enabled("reader"), enabled("readerReveal"), enabled("readerImages"), enabled("readerStyle")
    )
}
pub fn motion_script(opening: bool, reduce_motion: bool, settings: &crate::settings::Settings) -> String {
    format!("(()=>{{const opening={opening};const reduceMotion={reduce_motion};{}{}\n}})()", animation_settings(settings), include_str!("reader/motion.js"))
}
pub fn resources_script(cleanup: bool) -> String {
    format!("(()=>{{const cleanup={cleanup};{}\n}})()", include_str!("reader/resources.js"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sanitizes_active_content_and_resolves_relative_links() {
        let article = Article { title: "<unsafe> - Example".into(), byline: "By Alice".into(), site: "Example".into(), site_title: String::new(),
            content: r#"<script>alert(1)</script><iframe src="https://evil.test"></iframe><p onclick="alert(1)">正文 <a href="/next">next</a><a href="javascript:alert(1)">bad</a><img src="/photo.png" onerror="alert(1)"></p>"#.into(),
            length: 100, lang: "en".into(), sample: String::new(), published: String::new(), url: "https://example.test/article".into() };
        let html = html(&article, &Preferences::default(), "en");
        assert!(html.contains("Read the original on "));
        assert!(!html.contains("<script"));
        assert!(!html.contains("<iframe"));
        assert!(!html.contains("onclick"));
        assert!(!html.contains("onerror"));
        assert!(!html.contains("javascript:"));
        assert!(html.contains("https://example.test/next"));
        assert!(html.contains("https://example.test/photo.png"));
        assert!(html.contains("&lt;unsafe&gt;</h1>"));
        assert!(html.contains(">Alice</span>"));
    }
    #[test]
    fn preferences_are_bounded_and_legacy_sessions_have_defaults() {
        let mut p: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(p, Preferences::default());
        for _ in 0..30 {
            p.step("in");
        }
        assert_eq!(p.size, 32);
        for _ in 0..30 {
            p.step("out");
        }
        assert_eq!(p.size, 14);
        p.step("reset");
        assert_eq!(p.size, 20);
        p.theme = "';alert(1)//".into();
        assert!(!p.valid());
        assert_eq!(language("en", &"这是一篇中文文章".repeat(5)), "zh");
    }
}
