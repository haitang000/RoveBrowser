//! Evaluate app-owned scripts in a named WebView2 world outside the page's JavaScript.
use serde_json::{json, Value};
use std::rc::Rc;
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler,
    Microsoft::Web::WebView2::Win32::{ICoreWebView2, ICoreWebView2_11},
};
use windows::core::{Interface, HSTRING};

pub type Reply = Rc<dyn Fn(Option<Value>)>;
pub type Guard = Rc<dyn Fn() -> bool>;

pub struct FrameTarget<'a> {
    pub session: Option<&'a str>,
    pub id: &'a str,
    pub loader: Option<&'a str>,
}

pub fn protocol(
    core: &ICoreWebView2,
    session: Option<&str>,
    method: &str,
    parameters: Value,
    reply: Reply,
) {
    let failed = reply.clone();
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |error, result| {
            let value = if error.is_ok() {
                let text = result.to_string();
                if text.len() <= 8 * 1024 * 1024 {
                    serde_json::from_str(&text).ok()
                } else {
                    None
                }
            } else {
                None
            };
            reply(value);
            Ok(())
        }));
    // SAFETY: WebView2 and its callbacks stay on the owning UI thread.
    let method = HSTRING::from(method);
    let parameters = HSTRING::from(parameters.to_string());
    let sent = unsafe {
        if let Some(session) = session {
            core.cast::<ICoreWebView2_11>().and_then(|sen| {
                sen.CallDevToolsProtocolMethodForSession(
                    &HSTRING::from(session),
                    &method,
                    &parameters,
                    &handler,
                )
            })
        } else {
            core.CallDevToolsProtocolMethod(&method, &parameters, &handler)
        }
    };
    if sent.is_err() {
        failed(None);
    }
}

pub fn evaluate(
    core: &ICoreWebView2,
    world_name: &'static str,
    expression: String,
    can_execute: impl Fn() -> bool + 'static,
    reply: Reply,
) {
    let frame_core = core.clone();
    let can_execute: Guard = Rc::new(can_execute);
    protocol(
        core,
        None,
        "Page.getFrameTree",
        json!({}),
        Rc::new(move |tree| {
            let Some(frame) = tree
                .as_ref()
                .and_then(|v| v["frameTree"]["frame"]["id"].as_str())
                .filter(|_| can_execute())
            else {
                reply(None);
                return;
            };
            evaluate_frame(
                &frame_core,
                FrameTarget {
                    session: None,
                    id: frame,
                    loader: None,
                },
                world_name,
                expression.clone(),
                can_execute.clone(),
                reply.clone(),
            );
        }),
    );
}

pub fn evaluate_frame(
    core: &ICoreWebView2,
    frame: FrameTarget<'_>,
    world_name: &'static str,
    expression: String,
    can_execute: Guard,
    reply: Reply,
) {
    let eval_core = core.clone();
    let eval_session = frame.session.map(str::to_owned);
    let id = frame.id.to_owned();
    let loader = frame.loader.map(str::to_owned);
    protocol(
        core,
        frame.session,
        "Page.createIsolatedWorld",
        json!({"frameId": frame.id, "worldName": world_name}),
        Rc::new(move |world| {
            let Some(context) = world
                .as_ref()
                .and_then(|v| v["executionContextId"].as_u64())
                .filter(|_| can_execute())
            else {
                reply(None);
                return;
            };
            let dispatch_core = eval_core.clone();
            let dispatch_session = eval_session.clone();
            let params = json!({
                "contextId": context,
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true,
                "timeout": 3000,
            });
            let result_reply = reply.clone();
            let send = move || {
                let result_reply = result_reply.clone();
                protocol(
                    &dispatch_core,
                    dispatch_session.as_deref(),
                    "Runtime.evaluate",
                    params.clone(),
                    Rc::new(move |result| {
                        result_reply(result.and_then(|v| {
                            v.get("exceptionDetails")
                                .is_none()
                                .then(|| v["result"].get("value").cloned())
                                .flatten()
                        }));
                    }),
                );
            };
            let Some(loader) = loader.clone() else {
                send();
                return;
            };
            // A frame can reload at the same URL while its isolated world is being created.
            let id = id.clone();
            let can_execute = can_execute.clone();
            let reply = reply.clone();
            protocol(
                &eval_core,
                eval_session.as_deref(),
                "Page.getFrameTree",
                json!({}),
                Rc::new(move |tree| {
                    if !can_execute() {
                        reply(None);
                    } else if tree
                        .is_some_and(|tree| has_document(&tree["frameTree"], &id, &loader, 0))
                    {
                        send();
                    } else {
                        reply(Some(json!({"error": "stale_frame"})));
                    }
                }),
            );
        }),
    );
}

fn has_document(tree: &Value, id: &str, loader: &str, depth: u8) -> bool {
    if depth >= 16 {
        return false;
    }
    let frame = &tree["frame"];
    if frame["id"].as_str() == Some(id) {
        return frame["loaderId"].as_str() == Some(loader);
    }
    tree["childFrames"].as_array().is_some_and(|children| {
        children
            .iter()
            .any(|child| has_document(child, id, loader, depth + 1))
    })
}
