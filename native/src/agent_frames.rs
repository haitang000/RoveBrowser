//! Discover frames attached to this one WebView, including out-of-process iframes.
use crate::web_script::{protocol, Guard};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};
use webview2_com::{
    take_pwstr, DevToolsProtocolEventReceivedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
        ICoreWebView2DevToolsProtocolEventReceivedEventArgs2,
    },
};
use windows::core::{Interface, HSTRING, PWSTR};

const MAX_SESSIONS: usize = 32;
const MAX_FRAMES: usize = 64;
type CatalogReply = Rc<dyn Fn(Option<Catalog>)>;

#[derive(Clone)]
struct Session {
    id: String,
    frame: String,
    parent_frame: Option<String>,
}

#[derive(Default)]
pub struct Frames {
    core: RefCell<Option<ICoreWebView2>>,
    sessions: RefCell<BTreeMap<String, Session>>,
}

#[derive(Clone)]
pub struct Frame {
    pub id: String,
    pub url: String,
    pub session: Option<String>,
    pub loader: String,
    parent: Option<String>,
    session_root: bool,
}

impl Frame {
    pub fn reference(&self) -> String {
        format!("{}.{}", self.id, self.loader)
    }

    pub fn is_web(&self) -> bool {
        matches!(self.url.as_str(), "about:blank" | "about:srcdoc")
            || crate::agent_bridge::web_url(&self.url).is_some()
    }
}

pub struct Catalog {
    pub root: Frame,
    pub frames: BTreeMap<String, Frame>,
}

impl Catalog {
    pub fn listing(&self) -> Value {
        let frames: Vec<_> = self
            .frames
            .values()
            .filter(|frame| frame.id != self.root.id && frame.is_web())
            .map(|frame| {
                json!({
                    "frame": frame.reference(),
                    "url": (frame.url.len() <= 2048).then_some(&frame.url),
                    "parent": frame.parent.as_ref().and_then(|id| self.frames.get(id))
                        .filter(|parent| parent.id != self.root.id && parent.is_web())
                        .map(Frame::reference),
                })
            })
            .collect();
        json!({"frames": frames})
    }
}

impl Frames {
    pub fn catalog(self: &Rc<Self>, core: &ICoreWebView2, guard: Guard, reply: CatalogReply) {
        let subscribed = self.core.borrow().is_some();
        if subscribed || self.subscribe(core).is_err() {
            self.read_tree(core, guard, reply);
            return;
        }
        let core = core.clone();
        let frames = self.clone();
        auto_attach(
            &core,
            None,
            Rc::new({
                let core = core.clone();
                move |_| frames.read_tree(&core, guard.clone(), reply.clone())
            }),
        );
    }

    fn subscribe(self: &Rc<Self>, core: &ICoreWebView2) -> windows::core::Result<()> {
        let attached = Rc::downgrade(self);
        let detached = Rc::downgrade(self);
        let on_attach =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                if let (Some(frames), Some(args)) = (attached.upgrade(), args) {
                    frames.attached(&args);
                }
                Ok(())
            }));
        let on_detach =
            DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                if let (Some(frames), Some(args)) = (detached.upgrade(), args) {
                    if let Some(id) = event_json(&args)
                        .and_then(|event| event["sessionId"].as_str().map(str::to_owned))
                    {
                        frames.sessions.borrow_mut().remove(&id);
                    }
                }
                Ok(())
            }));
        // The receivers live with this WebView. Handlers only hold weak state.
        unsafe {
            let attach =
                core.GetDevToolsProtocolEventReceiver(&HSTRING::from("Target.attachedToTarget"))?;
            let detach =
                core.GetDevToolsProtocolEventReceiver(&HSTRING::from("Target.detachedFromTarget"))?;
            let mut token = 0;
            attach.add_DevToolsProtocolEventReceived(&on_attach, &mut token)?;
            if let Err(error) = detach.add_DevToolsProtocolEventReceived(&on_detach, &mut 0) {
                let _ = attach.remove_DevToolsProtocolEventReceived(token);
                return Err(error);
            }
        }
        *self.core.borrow_mut() = Some(core.clone());
        Ok(())
    }

    fn attached(&self, args: &ICoreWebView2DevToolsProtocolEventReceivedEventArgs) {
        let Some(event) = event_json(args) else {
            return;
        };
        let target = &event["targetInfo"];
        if target["type"] != "iframe" {
            return;
        }
        let (Some(id), Some(frame)) = (event["sessionId"].as_str(), target["targetId"].as_str())
        else {
            return;
        };
        let mut sessions = self.sessions.borrow_mut();
        if sessions.len() >= MAX_SESSIONS || sessions.contains_key(id) {
            return;
        }
        let parent_frame = target["parentFrameId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                let mut parent = PWSTR::null();
                // Newer runtimes identify the enclosing DevTools session.
                unsafe {
                    args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()
                        .ok()?
                        .SessionId(&mut parent)
                        .ok()?
                };
                sessions
                    .get(&take_pwstr(parent))
                    .map(|session| session.frame.clone())
            });
        sessions.insert(
            id.to_owned(),
            Session {
                id: id.to_owned(),
                frame: frame.to_owned(),
                parent_frame,
            },
        );
        drop(sessions);
        if let Some(core) = self.core.borrow().clone() {
            auto_attach(&core, Some(id), Rc::new(|_| {}));
        }
    }

    fn read_tree(self: &Rc<Self>, core: &ICoreWebView2, guard: Guard, reply: CatalogReply) {
        if !guard() {
            reply(None);
            return;
        }
        let frames = self.clone();
        let child_core = core.clone();
        protocol(
            core,
            None,
            "Page.getFrameTree",
            json!({}),
            Rc::new(move |value| {
                let Some(value) = value.filter(|_| guard()) else {
                    reply(None);
                    return;
                };
                let tree = &value["frameTree"];
                let Some(root) = read_frame(&tree["frame"], None, None) else {
                    reply(None);
                    return;
                };
                let mut catalog = Catalog {
                    root,
                    frames: BTreeMap::new(),
                };
                extend_tree(&mut catalog.frames, tree, None, None, 0);
                let sessions: Vec<_> = frames.sessions.borrow().values().cloned().collect();
                if sessions.is_empty() {
                    reply(Some(catalog));
                    return;
                }
                let root_id = catalog.root.id.clone();
                let pending = Rc::new(Cell::new(sessions.len()));
                let catalog = Rc::new(RefCell::new(Some(catalog)));
                for session in sessions {
                    let reply = reply.clone();
                    let catalog = catalog.clone();
                    let pending = pending.clone();
                    let guard = guard.clone();
                    let dispatch = session.id.clone();
                    let parent = session.parent_frame.unwrap_or_else(|| root_id.clone());
                    protocol(
                        &child_core,
                        Some(&dispatch),
                        "Page.getFrameTree",
                        json!({}),
                        Rc::new(move |value| {
                            if let Some(value) = value.filter(|_| guard()) {
                                let tree = &value["frameTree"];
                                if tree["frame"]["id"].as_str() == Some(&session.frame) {
                                    if let Some(catalog) = catalog.borrow_mut().as_mut() {
                                        extend_tree(
                                            &mut catalog.frames,
                                            tree,
                                            Some(&session.id),
                                            Some(&parent),
                                            0,
                                        );
                                    }
                                }
                            }
                            pending.set(pending.get() - 1);
                            if pending.get() == 0 {
                                let result = catalog.borrow_mut().take().filter(|_| guard());
                                reply(result);
                            }
                        }),
                    );
                }
            }),
        );
    }
}

fn auto_attach(core: &ICoreWebView2, session: Option<&str>, reply: crate::web_script::Reply) {
    protocol(
        core,
        session,
        "Target.setAutoAttach",
        json!({
            "autoAttach": true,
            "waitForDebuggerOnStart": false,
            "flatten": true,
            "filter": [{"type": "iframe"}, {"exclude": true}],
        }),
        reply,
    );
}

fn event_json(args: &ICoreWebView2DevToolsProtocolEventReceivedEventArgs) -> Option<Value> {
    let mut data = PWSTR::null();
    unsafe {
        args.ParameterObjectAsJson(&mut data).ok()?;
    }
    let data = take_pwstr(data);
    (data.len() <= 16 * 1024)
        .then(|| serde_json::from_str(&data).ok())
        .flatten()
}

fn read_frame(value: &Value, session: Option<&str>, parent: Option<&str>) -> Option<Frame> {
    let fragment = value["urlFragment"].as_str().unwrap_or("");
    let url = format!("{}{fragment}", value["url"].as_str()?);
    Some(Frame {
        id: value["id"].as_str()?.to_owned(),
        loader: value["loaderId"].as_str()?.to_owned(),
        url,
        session: session.map(str::to_owned),
        parent: value["parentId"].as_str().or(parent).map(str::to_owned),
        session_root: false,
    })
}

fn extend_tree(
    frames: &mut BTreeMap<String, Frame>,
    tree: &Value,
    session: Option<&str>,
    parent: Option<&str>,
    depth: u8,
) {
    if depth >= 16 {
        return;
    }
    let Some(mut frame) = read_frame(&tree["frame"], session, parent) else {
        return;
    };
    let id = frame.id.clone();
    if frames.len() >= MAX_FRAMES && !frames.contains_key(&id) {
        return;
    }
    frame.session_root = session.is_some() && depth == 0;
    if frame.session_root
        || !frames
            .get(&id)
            .is_some_and(|existing| existing.session_root)
    {
        frames.insert(id.clone(), frame);
    }
    if let Some(children) = tree["childFrames"].as_array() {
        for child in children {
            extend_tree(frames, child, session, Some(&id), depth + 1);
        }
    }
}
