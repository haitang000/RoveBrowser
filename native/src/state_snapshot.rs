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

// Move only the Vec headers while serializing the other fields with State's
// serde rules. Restore the live rows before handling the result.
fn snapshot_fields(state: &mut State) -> Value {
    let tabs = take(&mut state.tabs);
    let spaces = take(&mut state.spaces);
    let pins = take(&mut state.pins);
    let favorites = take(&mut state.favorites);
    let fields = serde_json::to_value(&*state);
    state.tabs = tabs;
    state.spaces = spaces;
    state.pins = pins;
    state.favorites = favorites;
    fields.expect("browser state is JSON")
}

fn list_patch<T: Clone + PartialEq + Serialize>(
    lists: &mut Map<String, Value>,
    key: &str,
    before: &mut Vec<T>,
    after: &[T],
    id: fn(&T) -> &str,
) {
    // Activation, navigation and title changes normally keep the same order.
    // Only build an index and send the surviving IDs on a structural change.
    let patch = if before.len() == after.len() && before.iter().map(id).eq(after.iter().map(id)) {
        let mut upsert = Vec::new();
        for (old, new) in before.iter_mut().zip(after) {
            if old != new {
                old.clone_from(new);
                upsert.push(new);
            }
        }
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
        *before = after.to_vec();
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

    pub fn message(&mut self, state: &mut State) -> Value {
        let Some(previous) = self.previous.as_mut() else {
            self.previous = Some(Snapshot::capture(state.clone()));
            self.sent_changes = true;
            return json!({"type": "state", "state": state});
        };
        let next_fields = snapshot_fields(state);
        let removed: Vec<_> = previous
            .fields
            .as_object()
            .unwrap()
            .keys()
            .filter(|key| next_fields.get(*key).is_none())
            .collect();
        let mut fields = Map::new();
        for (key, value) in next_fields.as_object().unwrap() {
            if previous.fields.get(key) != Some(value) {
                fields.insert(key.clone(), value.clone());
            }
        }
        let mut lists = Map::new();
        list_patch(&mut lists, "tabs", &mut previous.tabs, &state.tabs, |row| {
            &row.id
        });
        list_patch(
            &mut lists,
            "spaces",
            &mut previous.spaces,
            &state.spaces,
            |row| &row.id,
        );
        list_patch(&mut lists, "pins", &mut previous.pins, &state.pins, |row| {
            &row.id
        });
        list_patch(
            &mut lists,
            "favorites",
            &mut previous.favorites,
            &state.favorites,
            |row| &row.id,
        );
        self.sent_changes |= !fields.is_empty() || !removed.is_empty() || !lists.is_empty();
        let message =
            json!({"type": "statePatch", "fields": fields, "removed": removed, "lists": lists});
        previous.fields = next_fields;
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_rows_keep_their_cached_icons_and_leave_live_state_intact() {
        let mut state = State::default();
        state.tabs[0].favicon = Some("x".repeat(32_000));
        let mut publisher = Publisher::initialized(&state);
        let cached_icon = |p: &Publisher| {
            p.previous.as_ref().unwrap().tabs[0]
                .favicon
                .as_ref()
                .unwrap()
                .as_ptr()
        };
        let icon = cached_icon(&publisher);
        state.tabs[1].title = "Changed".into();
        let expected = json!(state);
        publisher.message(&mut state);
        assert_eq!(cached_icon(&publisher), icon);
        assert_eq!(json!(state), expected);
        assert_eq!(publisher.message(&mut state)["lists"], json!({}));
    }

    #[test]
    fn startup_reuses_the_injected_state_and_resyncs_a_late_receiver() {
        let mut state = State::default();
        let mut publisher = Publisher::initialized(&state);
        publisher.receiver_ready();
        let empty = json!({"type":"statePatch", "fields":{}, "removed":[], "lists":{}});
        assert_eq!(publisher.message(&mut state), empty);
        publisher.receiver_ready();
        assert_eq!(publisher.message(&mut state), empty);

        state.tabs[0].title = "Changed before popup ready".into();
        assert_eq!(
            publisher.message(&mut state)["lists"]["tabs"]["upsert"],
            json!([state.tabs[0]])
        );
        publisher.receiver_ready();
        state.sidebar_width = Some(300.);
        assert_eq!(
            publisher.message(&mut state),
            json!({"type":"state", "state":state})
        );
        assert_eq!(publisher.message(&mut state), empty);
    }

    #[test]
    fn mixed_updates_send_only_changed_rows_and_keep_serde_field_names() {
        let mut state = State::default();
        let mut publisher = Publisher::default();
        assert_eq!(publisher.message(&mut state)["state"], json!(state));

        state.spaces[0].paint.hue2 = Some(0.4);
        state.favorites[0].favicon = Some("updated".into());
        let pin = state.favorites.pop().unwrap();
        state.pins.push(pin.clone());
        state.tabs[0].custom_title = Some("Renamed".into());
        state.tabs[1].muted = true;
        state.sidebar_width = Some(328.);
        let patch = publisher.message(&mut state);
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
            publisher.message(&mut state),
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
        assert_eq!(publisher.message(&mut state)["type"], "state");
        state.active_tab = state.tabs[1].id.clone();
        state.tabs[1].last_activated += 1;
        let patch = publisher.message(&mut state);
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
        let patch = publisher.message(&mut state);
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
        publisher.message(&mut state);
        state.sidebar_width = None;
        state.tabs.clear();
        let patch = publisher.message(&mut state);
        assert!(patch["removed"]
            .as_array()
            .unwrap()
            .contains(&json!("sidebarWidth")));
        assert_eq!(patch["lists"]["tabs"]["order"], json!([]));
    }
}
