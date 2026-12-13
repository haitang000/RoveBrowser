//! Send native Chromium input to one WebView. No Windows-wide input injection.
use crate::{
    agent_bridge::{KeyModifier, PointerButton, PointerEvent},
    web_script::{protocol, Guard, Reply},
};
use serde_json::{json, Value};
use std::rc::Rc;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;

pub struct Input {
    steps: Vec<(&'static str, Value)>,
}

impl Input {
    pub fn key(key: &str, modifiers: &[KeyModifier]) -> Result<Self, &'static str> {
        let flags = modifiers.iter().fold(0, |flags, modifier| {
            flags
                | match modifier {
                    KeyModifier::Alt => 1,
                    KeyModifier::Ctrl => 2,
                    KeyModifier::Meta => 4,
                    KeyModifier::Shift => 8,
                }
        });
        let (code, key, virtual_key, text) =
            key_definition(key, flags & 8 != 0).ok_or("invalid_key")?;
        let mut down = json!({
            "type": "rawKeyDown", "modifiers": flags, "key": key, "code": code,
            "windowsVirtualKeyCode": virtual_key, "nativeVirtualKeyCode": virtual_key,
        });
        let mut up = down.clone();
        up["type"] = json!("keyUp");
        if flags & 7 == 0 && !text.is_empty() {
            down["type"] = json!("keyDown");
            down["text"] = json!(text);
        }
        Ok(Self {
            steps: vec![
                ("Input.dispatchKeyEvent", down),
                ("Input.dispatchKeyEvent", up),
            ],
        })
    }

    pub fn fill(text: &str) -> Self {
        let select_all = Self::key("a", &[KeyModifier::Ctrl]).expect("fixed key is valid");
        let mut steps = select_all.steps;
        if text.is_empty() {
            let backspace = Self::key("Backspace", &[]).expect("fixed key is valid");
            steps.extend(backspace.steps);
        } else {
            steps.push(("Input.insertText", json!({"text": text})));
        }
        Self { steps }
    }

    pub fn pointer(event: PointerEvent) -> Result<(Self, Value), &'static str> {
        fn mouse(action: &str, x: f64, y: f64) -> Value {
            json!({"type": action, "x": x, "y": y})
        }
        fn move_to(x: u32, y: u32) -> Value {
            mouse("mouseMoved", f64::from(x), f64::from(y))
        }
        fn button_event(action: &str, x: u32, y: u32, button: PointerButton, count: u8) -> Value {
            let (name, mask) = match button {
                PointerButton::Left => ("left", 1),
                PointerButton::Middle => ("middle", 4),
                PointerButton::Right => ("right", 2),
            };
            let mut event = mouse(action, f64::from(x), f64::from(y));
            event["button"] = json!(name);
            event["buttons"] = json!(if action == "mousePressed" { mask } else { 0 });
            event["clickCount"] = json!(count);
            event
        }
        let (steps, points) = match event {
            PointerEvent::Move { x, y } => (vec![move_to(x, y)], json!([[x, y]])),
            PointerEvent::Click { x, y, button } => (
                vec![
                    move_to(x, y),
                    button_event("mousePressed", x, y, button, 1),
                    button_event("mouseReleased", x, y, button, 1),
                ],
                json!([[x, y]]),
            ),
            PointerEvent::DoubleClick { x, y } => {
                let mut steps = vec![move_to(x, y)];
                for count in 1..=2 {
                    steps.push(button_event(
                        "mousePressed",
                        x,
                        y,
                        PointerButton::Left,
                        count,
                    ));
                    steps.push(button_event(
                        "mouseReleased",
                        x,
                        y,
                        PointerButton::Left,
                        count,
                    ));
                }
                (steps, json!([[x, y]]))
            }
            PointerEvent::Drag { x, y, to_x, to_y } => {
                let mut steps = vec![
                    move_to(x, y),
                    button_event("mousePressed", x, y, PointerButton::Left, 1),
                ];
                for step in 1..=5 {
                    let amount = f64::from(step) / 5.0;
                    let mut event = mouse(
                        "mouseMoved",
                        f64::from(x) + (f64::from(to_x) - f64::from(x)) * amount,
                        f64::from(y) + (f64::from(to_y) - f64::from(y)) * amount,
                    );
                    event["button"] = json!("left");
                    event["buttons"] = json!(1);
                    steps.push(event);
                }
                steps.push(button_event(
                    "mouseReleased",
                    to_x,
                    to_y,
                    PointerButton::Left,
                    1,
                ));
                (steps, json!([[x, y], [to_x, to_y]]))
            }
            PointerEvent::Wheel { x, y, dx, dy } => {
                if dx.unsigned_abs() > 16000 || dy.unsigned_abs() > 16000 {
                    return Err("invalid_scroll");
                }
                let mut event = mouse("mouseWheel", f64::from(x), f64::from(y));
                event["deltaX"] = json!(dx);
                event["deltaY"] = json!(dy);
                (vec![event], json!([[x, y]]))
            }
        };
        Ok((
            Self {
                steps: steps.into_iter().map(|step| ("Input.dispatchMouseEvent", step)).collect(),
            },
            points,
        ))
    }

    pub fn send(
        self: Rc<Self>,
        core: &ICoreWebView2,
        session: Option<String>,
        guard: Guard,
        reply: Reply,
    ) {
        self.send_step(core, session, guard, reply, 0);
    }

    fn send_step(
        self: Rc<Self>,
        core: &ICoreWebView2,
        session: Option<String>,
        guard: Guard,
        reply: Reply,
        index: usize,
    ) {
        let Some((method, step)) = self.steps.get(index) else {
            reply(Some(json!({"applied": true})));
            return;
        };
        if !guard() {
            reply(None);
            return;
        }
        let next_core = core.clone();
        let next_session = session.clone();
        protocol(
            core,
            session.as_deref(),
            method,
            step.clone(),
            Rc::new(move |value| {
                if value.is_none() {
                    reply(None);
                } else {
                    self.clone().send_step(
                        &next_core,
                        next_session.clone(),
                        guard.clone(),
                        reply.clone(),
                        index + 1,
                    );
                }
            }),
        );
    }
}

fn key_definition(key: &str, shift: bool) -> Option<(String, String, u16, String)> {
    let named = match key {
        "Enter" => Some(("Enter", "Enter", 13, "\r")),
        "Tab" => Some(("Tab", "Tab", 9, "")),
        "Escape" => Some(("Escape", "Escape", 27, "")),
        "Backspace" => Some(("Backspace", "Backspace", 8, "")),
        "Delete" => Some(("Delete", "Delete", 46, "")),
        "Insert" => Some(("Insert", "Insert", 45, "")),
        "Space" | " " => Some(("Space", " ", 32, " ")),
        "ArrowLeft" => Some(("ArrowLeft", "ArrowLeft", 37, "")),
        "ArrowUp" => Some(("ArrowUp", "ArrowUp", 38, "")),
        "ArrowRight" => Some(("ArrowRight", "ArrowRight", 39, "")),
        "ArrowDown" => Some(("ArrowDown", "ArrowDown", 40, "")),
        "Home" => Some(("Home", "Home", 36, "")),
        "End" => Some(("End", "End", 35, "")),
        "PageUp" => Some(("PageUp", "PageUp", 33, "")),
        "PageDown" => Some(("PageDown", "PageDown", 34, "")),
        _ => None,
    };
    if let Some((code, key, virtual_key, text)) = named {
        return Some((code.into(), key.into(), virtual_key, text.into()));
    }
    let [byte] = key.as_bytes() else { return None };
    let ch = char::from(*byte);
    if ch.is_ascii_alphabetic() {
        let upper = ch.to_ascii_uppercase();
        let printable = if shift { upper } else { ch };
        return Some((
            format!("Key{upper}"),
            printable.to_string(),
            upper as u16,
            printable.to_string(),
        ));
    }
    let groups = [
        ("1!", "Digit1", 49),
        ("2@", "Digit2", 50),
        ("3#", "Digit3", 51),
        ("4$", "Digit4", 52),
        ("5%", "Digit5", 53),
        ("6^", "Digit6", 54),
        ("7&", "Digit7", 55),
        ("8*", "Digit8", 56),
        ("9(", "Digit9", 57),
        ("0)", "Digit0", 48),
        ("-_", "Minus", 189),
        ("=+", "Equal", 187),
        ("[{", "BracketLeft", 219),
        ("]}", "BracketRight", 221),
        ("\\|", "Backslash", 220),
        (";:", "Semicolon", 186),
        ("'\"", "Quote", 222),
        ("`~", "Backquote", 192),
        (",<", "Comma", 188),
        (".>", "Period", 190),
        ("/?", "Slash", 191),
    ];
    let (characters, code, virtual_key) = groups
        .into_iter()
        .find(|(chars, _, _)| chars.contains(ch))?;
    let printable = if shift {
        characters.chars().nth(1)?
    } else {
        ch
    };
    Some((
        code.into(),
        printable.to_string(),
        virtual_key,
        printable.to_string(),
    ))
}
