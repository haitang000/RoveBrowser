//! Send changed rows rather than resending every cached icon on each activation.
use crate::model::{Favorite, Space, State, Tab};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::mem::take;

#[derive(Default)]
pub struct Publisher {
    previous: Option<Snapshot>,
    sent_changes: bool,
}

// Compare the large lists as typed rows. The other fields still use State's
// serde rules, including optional fields that disappear when reset.
struct Snapshot {
    tabs: Vec<Tab>,
    spaces: Vec<Space>,
    pins: Vec<Favorite>,
    favorites: Vec<Favorite>,
    fields: Value,
}

impl Snapshot {
    fn capture(mut state: State) -> Self {
        Self {
            tabs: take(&mut state.tabs),
            spaces: take(&mut state.spaces),
            pins: take(&mut state.pins),
            favorites: take(&mut state.favorites),
            fields: serde_json::to_value(state).expect("browser state is JSON"),
        }
    }
}

fn list_patch<T: PartialEq + Serialize>(
    lists: &mut Map<String, Value>,
    key: &str,
    before: &[T],
    after: &[T],
    id: fn(&T) -> &str,
) {
    // Activation, navigation and title changes normally keep the same order.
    // Only build an index and send the surviving IDs on a structural change.
    let patch = if before.len() == after.len() && before.iter().map(id).eq(after.iter().map(id)) {
        let upsert: Vec<_> = before
            .iter()
            .zip(after)
            .filter_map(|(old, new)| (old != new).then_some(new))
            .collect();
        if upsert.is_empty() {
            return;
        }
        json!({"upsert": upsert})
    } else {
        let by_id: HashMap<_, _> = before.iter().map(|row| (id(row), row)).collect();
        let upsert: Vec<_> = after
            .iter()
            .filter(|row| by_id.get(id(row)).copied() != Some(*row))
            .collect();
        let order: Vec<_> = after.iter().map(id).collect();
        json!({"upsert": upsert, "order": order})
    };
    lists.insert(key.to_owned(), patch);
}

impl Publisher {
    /// Both WebViews receive the same initial state in their startup script.
    #[cfg(any(windows, test))]
    pub fn initialized(state: &State) -> Self {
        Self {
            previous: Some(Snapshot::capture(state.clone())),
            sent_changes: false,
        }
    }

    /// A late or reloaded WebView may have missed a patch. In that case the
    /// next broadcast must establish a common base for both receivers again.
    #[cfg(any(windows, test))]
    pub fn receiver_ready(&mut self) {
        if self.sent_changes {
            self.previous = None;
        }
    }

    pub fn message(&mut self, state: &State) -> Value {
        let next = Snapshot::capture(state.clone());
        let Some(previous) = self.previous.replace(next) else {
            self.sent_changes = true;
            return json!({"type": "state", "state": state});
        };
        let next = self.previous.as_ref().unwrap();
        let removed: Vec<_> = previous
            .fields
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| next.fields.get(*key).is_none())
            .collect();
        let mut fields = Map::new();
        for (key, value) in next.fields.as_object().unwrap() {
            if previous.fields.get(key) != Some(value) {
                fields.insert(key.clone(), value.clone());
            }
        }
        let mut lists = Map::new();
        list_patch(&mut lists, "tabs", &previous.tabs, &next.tabs, |row| {
            &row.id
        });
        list_patch(
            &mut lists,
            "spaces",
            &previous.spaces,
            &next.spaces,
            |row| &row.id,
        );
        list_patch(&mut lists, "pins", &previous.pins, &next.pins, |row| {
            &row.id
        });
        list_patch(
            &mut lists,
            "favorites",
            &previous.favorites,
            &next.favorites,
            |row| &row.id,
        );
        self.sent_changes |= !fields.is_empty() || !removed.is_empty() || !lists.is_empty();
        json!({"type": "statePatch", "fields": fields, "removed": removed, "lists": lists})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_reuses_the_injected_state_and_resyncs_a_late_receiver() {
        let mut state = State::default();
        let mut publisher = Publisher::initialized(&state);
        publisher.receiver_ready();
        let empty = json!({"type":"statePatch", "fields":{}, "removed":[], "lists":{}});
        assert_eq!(publisher.message(&state), empty);
        publisher.receiver_ready();
        assert_eq!(publisher.message(&state), empty);

        state.tabs[0].title = "Changed before popup ready".into();
        assert_eq!(
            publisher.message(&state)["lists"]["tabs"]["upsert"],
            json!([state.tabs[0]])
        );
        publisher.receiver_ready();
        state.sidebar_width = Some(300.);
        assert_eq!(
            publisher.message(&state),
            json!({"type":"state", "state":state})
        );
        assert_eq!(publisher.message(&state), empty);
    }

    #[test]
    fn mixed_updates_send_only_changed_rows_and_keep_serde_field_names() {
        let mut state = State::default();
        let mut publisher = Publisher::default();
        assert_eq!(publisher.message(&state)["state"], json!(state));

        state.spaces[0].paint.hue2 = Some(0.4);
        state.favorites[0].favicon = Some("updated".into());
        let pin = state.favorites.pop().unwrap();
        state.pins.push(pin.clone());
        state.tabs[0].custom_title = Some("Renamed".into());
        state.tabs[1].muted = true;
        state.sidebar_width = Some(328.);
        let patch = publisher.message(&state);
        assert_eq!(patch["fields"], json!({"sidebarWidth": 328.}));
        assert_eq!(patch["lists"]["tabs"], json!({"upsert": &state.tabs[..2]}));
        assert_eq!(
            patch["lists"]["spaces"],
            json!({"upsert": [state.spaces[0]]})
        );
        assert_eq!(patch["lists"]["pins"]["upsert"], json!([pin]));
        assert_eq!(
            patch["lists"]["favorites"]["upsert"],
            json!([state.favorites[0]])
        );
        assert_eq!(
            publisher.message(&state),
            json!({
                "type": "statePatch", "fields": {}, "removed": [], "lists": {}
            })
        );
    }

    #[test]
    fn activation_sends_one_changed_row_and_reordering_keeps_the_full_order() {
        let mut state = State::default();
        for tab in &mut state.tabs {
            tab.favicon = Some("x".repeat(32_000));
        }
        let mut publisher = Publisher::default();
        assert_eq!(publisher.message(&state)["type"], "state");
        state.active_tab = state.tabs[1].id.clone();
        state.tabs[1].last_activated += 1;
        let patch = publisher.message(&state);
        assert_eq!(patch["fields"]["activeTab"], state.active_tab);
        assert_eq!(
            patch["lists"]["tabs"]["upsert"].as_array().unwrap().len(),
            1
        );
        assert!(patch["lists"]["tabs"].get("order").is_none());
        assert!(patch["lists"].get("spaces").is_none());
        assert!(patch.to_string().len() < serde_json::to_string(&state).unwrap().len() / 2);
        state.tabs.swap(0, 1);
        state.tabs.pop();
        let patch = publisher.message(&state);
        assert_eq!(patch["lists"]["tabs"]["upsert"], json!([]));
        assert_eq!(
            patch["lists"]["tabs"]["order"],
            json!(state.tabs.iter().map(|tab| &tab.id).collect::<Vec<_>>())
        );
    }

    #[test]
    fn removed_optional_fields_and_empty_lists_are_explicit() {
        let mut state = State {
            sidebar_width: Some(300.),
            ..State::default()
        };
        let mut publisher = Publisher::default();
        publisher.message(&state);
        state.sidebar_width = None;
        state.tabs.clear();
        let patch = publisher.message(&state);
        assert!(patch["removed"]
            .as_array()
            .unwrap()
            .contains(&json!("sidebarWidth")));
        assert_eq!(patch["lists"]["tabs"]["order"], json!([]));
    }
}
