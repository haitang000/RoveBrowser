use crate::downloads::DownloadItem;
use crate::model::State;
use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::Path;
#[derive(Debug, Serialize)]
pub struct Entry {
    title: String,
    url: String,
}
// Only fixed-shape preference objects have a schema. Shortcuts and animation
// overrides are maps whose keys are user data, not preference field names.
#[derive(Clone, Debug, Default)]
pub(crate) struct FutureSettings(Vec<(&'static str, Map<String, Value>)>);

fn decode_session(json: &str) -> serde_json::Result<State> {
    // Keep the common path fast and the command deserializer strict.
    let error = match serde_json::from_str(json) {
        Ok(state) => return Ok(state),
        Err(error) if error.is_data() => error,
        Err(error) => return Err(error),
    };
    let mut session: Value = serde_json::from_str(json)?;
    let defaults = serde_json::to_value(crate::settings::Settings::default())?;
    let mut future = FutureSettings::default();
    for path in ["", "/permissionDefaults", "/codexAccess"] {
        let Some(fields) = session.get_mut("settings")
            .and_then(|s| s.pointer_mut(path))
            .and_then(Value::as_object_mut)
        else { continue };
        let Some(known) = defaults.pointer(path) else { continue };
        let mut extra = Map::new();
        fields.retain(|key, value| {
            if known.get(key).is_some() {
                return true;
            }
            extra.insert(key.clone(), value.take());
            false
        });
        if !extra.is_empty() {
            future.0.push((path, extra));
        }
    }
    if future.0.is_empty() {
        return Err(error);
    }
    // Malformed known fields must still fail rather than resetting the session.
    let mut state: State = serde_json::from_value(session)?;
    state.future_settings = future;
    Ok(state)
}

pub(crate) fn encode_session(state: &State) -> serde_json::Result<String> {
    if state.future_settings.0.is_empty() {
        return serde_json::to_string(state);
    }
    let mut session = serde_json::to_value(state)?;
    for (path, extra) in &state.future_settings.0 {
        let fields = session["settings"]
            .pointer_mut(path)
            .and_then(Value::as_object_mut)
            .ok_or_else(|| <serde_json::Error as serde::ser::Error>::custom(
                format!("missing settings object at settings{path}"),
            ))?;
        fields.extend(extra.clone());
    }
    serde_json::to_string(&session)
}

pub struct Storage {
    pub(crate) conn: Connection,
}
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

impl Storage {
    pub fn open(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        #[cfg(windows)]
        if crate::inprivate::enabled() {
            return Ok(Self::memory()?);
        }
        std::fs::create_dir_all(path)?;
        Ok(Self::initialize(Connection::open(path.join("era.sqlite"))?)?)
    }
    #[cfg(windows)]
    pub(crate) fn memory() -> rusqlite::Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }
    fn initialize(mut conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; CREATE TABLE IF NOT EXISTS session(id INTEGER PRIMARY KEY CHECK(id=1),json TEXT NOT NULL); CREATE TABLE IF NOT EXISTS history(url TEXT PRIMARY KEY,title TEXT NOT NULL,visited INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS downloads(id TEXT PRIMARY KEY,started INTEGER NOT NULL,json TEXT NOT NULL); CREATE TABLE IF NOT EXISTS imported_logins(id TEXT PRIMARY KEY, origin TEXT NOT NULL, secret BLOB NOT NULL); CREATE INDEX IF NOT EXISTS imported_logins_origin ON imported_logins(origin);")?;
        conn.execute("CREATE TABLE IF NOT EXISTS site_permissions(scope TEXT PRIMARY KEY, allowed INTEGER NOT NULL CHECK(allowed IN (0,1)))", [])?;
        #[cfg(windows)]
        conn.execute("CREATE TABLE IF NOT EXISTS window_size(
            id INTEGER PRIMARY KEY CHECK(id=1), width REAL NOT NULL, height REAL NOT NULL,
            maximized INTEGER NOT NULL)", [])?;
        crate::history::migrate(&mut conn)?;
        conn.execute("CREATE INDEX IF NOT EXISTS history_recent ON history(visited DESC, url DESC)", [])?;
        conn.execute("CREATE INDEX IF NOT EXISTS history_popular ON history(visit_count DESC, visited DESC, url DESC)", [])?;
        Ok(Self { conn })
    }
    #[cfg(windows)]
    pub fn window_size(&self) -> Option<WindowSize> {
        self.conn.query_row(
            "SELECT width, height, maximized FROM window_size WHERE id=1",
            [],
            |row| Ok(WindowSize { width: row.get(0)?, height: row.get(1)?, maximized: row.get(2)? }),
        ).ok().filter(|size| (480.0..=65535.0).contains(&size.width)
            && (400.0..=65535.0).contains(&size.height))
    }
    #[cfg(windows)]
    pub fn save_window_size(&self, size: WindowSize) -> rusqlite::Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO window_size(id,width,height,maximized) VALUES(1,?1,?2,?3)",
            params![size.width, size.height, size.maximized],
        )?;
        Ok(())
    }
    // Run once on the search thread. Never delay the window or wait behind
    // a profile writer for this optional migration. A later launch can retry.
    pub fn prepare_history_index(path: &Path) -> rusqlite::Result<()> {
        #[cfg(windows)]
        if crate::inprivate::enabled() { return Ok(()); }
        let mut conn = Connection::open_with_flags(path.join("era.sqlite"), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        conn.busy_timeout(std::time::Duration::ZERO)?;
        ensure_history_index(&mut conn)
    }
    pub fn open_read_only(path: &Path) -> rusqlite::Result<Self> {
        #[cfg(windows)]
        if crate::inprivate::enabled() { return Self::memory(); }
        let conn = Connection::open_with_flags(path.join("era.sqlite"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok(Self { conn })
    }
    pub fn load(&self) -> Result<State, Box<dyn std::error::Error>> {
        let mut q = self.conn.prepare("SELECT json FROM session WHERE id=1")?;
        let mut rows = q.query([])?;
        if let Some(row) = rows.next()? {
            let json: String = row.get(0)?;
            let mut s = decode_session(&json)?;
            s.repair();
            Ok(s)
        } else {
            Ok(State::first_run())
        }
    }
    pub fn save(&self, s: &State) -> Result<(), Box<dyn std::error::Error>> {
        self.conn.execute("INSERT INTO session(id,json) VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET json=excluded.json",[encode_session(s)?])?;
        Ok(())
    }
    pub fn visit(&self, title: &str, url: &str, visited: i64) -> rusqlite::Result<usize> {
        self.conn.execute("INSERT INTO history(url,title,visited) VALUES(?1,?2,?3) ON CONFLICT(url) DO UPDATE SET title=CASE WHEN excluded.title='' THEN history.title ELSE excluded.title END,visited=MAX(history.visited,excluded.visited),visit_count=history.visit_count+1",params![url,title,visited])
    }
    pub fn update_history_title(&self, title: &str, url: &str) -> rusqlite::Result<usize> {
        self.conn.execute("UPDATE history SET title=?1 WHERE url=?2 AND ?1<>'' AND title<>?1", params![title,url])
    }
    pub fn clear_history(&self) -> rusqlite::Result<usize> { self.conn.execute("DELETE FROM history", []) }
    /// Newest first, capped by the caller's model. Malformed rows are skipped so
    /// one broken download record cannot stop the browser from starting.
    pub fn load_downloads(&self) -> rusqlite::Result<Vec<DownloadItem>> {
        let mut q = self.conn.prepare("SELECT json FROM downloads ORDER BY started DESC LIMIT 50")?;
        let rows = q.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows
            .filter_map(|row| row.ok())
            .filter_map(|json| serde_json::from_str::<DownloadItem>(&json).ok())
            .collect())
    }
    /// The list is small (≤50), so a full rewrite keeps every transition simple.
    pub fn save_downloads(&mut self, items: &[DownloadItem]) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM downloads", [])?;
        for item in items {
            let json = serde_json::to_string(item).unwrap_or_default();
            tx.execute(
                "INSERT OR REPLACE INTO downloads(id,started,json) VALUES(?1,?2,?3)",
                params![item.id, item.started as i64, json],
            )?;
        }
        tx.commit()
    }
    pub fn search(&self, text: &str) -> rusqlite::Result<Vec<Entry>> {
        // Common terms are faster on the recent index. Bound the posting list
        // before sorting, and keep the original literal predicate in both paths.
        if text.chars().nth(2).is_some() && !text.contains('\0') && self.conn.table_exists(None, "history_fts")? {
            let phrase = format!("\"{}\"", text.replace('"', "\"\""));
            let mut count = self.conn.prepare_cached(
                "SELECT count(*) FROM (SELECT rowid FROM history_fts WHERE history_fts MATCH ?1 LIMIT 513)"
            )?;
            let candidates: i64 = count.query_row([&phrase], |r| r.get(0))?;
            if candidates == 0 { return Ok(Vec::new()); }
            if candidates <= 512 {
                let mut q = self.conn.prepare_cached(
                    "SELECT title,url FROM history
                     WHERE rowid IN (SELECT rowid FROM history_fts WHERE history_fts MATCH ?2)
                       AND (instr(lower(title),lower(?1))>0 OR instr(lower(url),lower(?1))>0)
                     ORDER BY visited DESC, url DESC LIMIT 30"
                )?;
                let rows = q.query_map(params![text, phrase], |r| {
                    Ok(Entry { title: r.get(0)?, url: r.get(1)? })
                })?;
                return rows.collect();
            }
        }
        let mut q=self.conn.prepare_cached("SELECT title,url FROM history WHERE instr(lower(title),lower(?1))>0 OR instr(lower(url),lower(?1))>0 ORDER BY visited DESC, url DESC LIMIT 30")?;
        let entries = q
            .query_map([text], |r| {
                Ok(Entry {
                    title: r.get(0)?,
                    url: r.get(1)?,
                })
            })?
            .collect();
        entries
    }
}

fn ensure_history_index(conn: &mut Connection) -> rusqlite::Result<()> {
    if conn.table_exists(None, "history_fts")? { return Ok(()); }
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    if !tx.table_exists(None, "history_fts")? {
        // External content keeps titles and URLs in history. Triggers also cover
        // import, clear, undo and writes from other profile connections.
        tx.execute_batch(
            "CREATE VIRTUAL TABLE history_fts USING fts5(title,url,content='history',tokenize='trigram');
             CREATE TRIGGER history_fts_insert AFTER INSERT ON history BEGIN
               INSERT INTO history_fts(rowid,title,url) VALUES(new.rowid,new.title,new.url);
             END;
             CREATE TRIGGER history_fts_delete AFTER DELETE ON history BEGIN
               INSERT INTO history_fts(history_fts,rowid,title,url) VALUES('delete',old.rowid,old.title,old.url);
             END;
             CREATE TRIGGER history_fts_update AFTER UPDATE OF title,url ON history
             WHEN old.title <> new.title OR old.url <> new.url BEGIN
               INSERT INTO history_fts(history_fts,rowid,title,url) VALUES('delete',old.rowid,old.title,old.url);
               INSERT INTO history_fts(rowid,title,url) VALUES(new.rowid,new.title,new.url);
             END;
             INSERT INTO history_fts(history_fts) VALUES('rebuild');"
        )?;
    }
    tx.commit()
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Command;

    #[test]
    fn history_index_preserves_literal_search_and_tracks_changes() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE history(url TEXT PRIMARY KEY,title TEXT NOT NULL,visited INTEGER NOT NULL);
            INSERT INTO history VALUES('https://example.test/', 'Rove 中文搜索 a\"b %_! ÉCOLE', 5)").unwrap();
        let mut db = Storage::initialize(conn).unwrap();
        assert_eq!(db.search("roVE").unwrap().len(), 1);
        ensure_history_index(&mut db.conn).unwrap();
        ensure_history_index(&mut db.conn).unwrap();
        for query in ["roVE", "中文搜", "中文", "a\"b", "%_!", "example.test", "École"] {
            assert_eq!(db.search(query).unwrap().len(), 1, "{query}");
        }
        assert!(db.search("école").unwrap().is_empty());
        db.update_history_title("Changed", "https://example.test/").unwrap();
        assert!(db.search("rove").unwrap().is_empty());
        assert_eq!(db.search("changed").unwrap().len(), 1);
        let mut undo = Vec::new();
        crate::history::edit(&mut db.conn, crate::history::Edit::Clear { since: None }, &mut undo).unwrap();
        assert!(db.search("changed").unwrap().is_empty());
        crate::history::edit(&mut db.conn, crate::history::Edit::Undo, &mut undo).unwrap();
        assert_eq!(db.search("changed").unwrap().len(), 1);
        db.clear_history().unwrap();
        assert!(db.search("changed").unwrap().is_empty());
        db.conn.execute_batch("WITH RECURSIVE x(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM x WHERE i<600)
            INSERT INTO history(url,title,visited) SELECT 'https://example.test/'||i,'Common '||i,i FROM x").unwrap();
        let recent = db.search("common").unwrap();
        assert_eq!(recent.len(), 30);
        assert_eq!(recent[0].title, "Common 600");
        assert_eq!(db.search("common 59").unwrap()[0].title, "Common 599");
    }

    #[test]
    fn future_preferences_survive_settings_edits_and_restart() {
        let path = std::env::temp_dir().join(format!("rove-future-{}", uuid::Uuid::new_v4()));
        let mut session = serde_json::to_value(State::default()).unwrap();
        let settings = &mut session["settings"];
        settings["futureSidebar"] = serde_json::json!({"edges": ["right", null]});
        settings["permissionDefaults"]["futureSensor"] = Value::from("block");
        settings["codexAccess"]["futurePolicy"] = Value::from(false);
        settings["sidebarRight"] = Value::from(true);
        settings.as_object_mut().unwrap().remove("oneSpacePerSwipe");
        {
            let db = Storage::open(&path).unwrap();
            db.conn.execute("INSERT INTO session(id,json) VALUES(1,?1)", [session.to_string()]).unwrap();
            let mut state = db.load().unwrap();
            assert!(state.settings.sidebar_right);
            assert!(!state.settings.one_space_per_swipe);
            assert!(serde_json::to_value(&state).unwrap()["settings"].get("futureSidebar").is_none());
            let mut settings = state.settings.clone();
            settings.sidebar_right = false;
            state.apply(&Command::UpdateSettings { settings }).unwrap();
            db.save(&state).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let state = db.load().unwrap();
            assert!(!state.settings.sidebar_right);
            let saved: Value = serde_json::from_str(&encode_session(&state).unwrap()).unwrap();
            for key in ["futureSidebar", "permissionDefaults", "codexAccess"] {
                assert_eq!(saved["settings"][key], session["settings"][key]);
            }
        }
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn compatibility_does_not_relax_commands_or_accept_corrupt_sessions() {
        let mut session = serde_json::to_value(State::default()).unwrap();
        session["settings"]["futureSidebar"] = Value::from(true);
        assert!(serde_json::from_value::<crate::settings::Settings>(session["settings"].clone()).is_err());
        session["settings"]["sidebarRight"] = Value::from("invalid");
        assert!(decode_session(&session.to_string()).is_err());
        assert!(decode_session("{").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn window_size_survives_restart_independently_of_session() {
        let path = std::env::temp_dir().join(format!("rove-size-{}", uuid::Uuid::new_v4()));
        let mut size = WindowSize { width: 960.5, height: 720., maximized: false };
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.window_size(), None);
        db.save_window_size(size).unwrap();
        assert_eq!(db.window_size(), Some(size));
        size.maximized = true;
        db.save_window_size(size).unwrap();
        db.save(&State::first_run()).unwrap();
        drop(db);
        let db = Storage::open(&path).unwrap();
        assert_eq!(db.window_size(), Some(size));
        db.save_window_size(WindowSize { width: 0., ..size }).unwrap();
        assert_eq!(db.window_size(), None);
        drop(db);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn split_ratios_upgrade_legacy_sessions_and_follow_each_pair_after_restart() {
        let path = std::env::temp_dir().join(format!("rove-split-{}", uuid::Uuid::new_v4()));
        let (left, right, other_left, other_right);
        {
            let db = Storage::open(&path).unwrap();
            let mut state = State::default();
            left = state.active_tab.clone();
            state.new_tab("https://left.example").unwrap();
            right = state.active_tab.clone();
            state.apply(&Command::Split { id: left.clone(), other: right.clone() }).unwrap();
            state.new_tab("https://work.example").unwrap();
            other_left = state.active_tab.clone();
            state.new_tab("https://personal.example").unwrap();
            other_right = state.active_tab.clone();
            state.apply(&Command::Split { id: other_left.clone(), other: other_right.clone() }).unwrap();
            let legacy = serde_json::to_value(&state).unwrap();
            assert!(legacy.get("splitRatios").is_none());
            db.save(&state).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.split_ratio(&left, &right), 0.5);
            assert_eq!(state.active_split_ratio(), 0.5);
            assert!(state.set_split_ratio(&left, &right, 0.625));
            assert!(state.set_split_ratio(&other_left, &other_right, 0.375));
            assert!(!state.set_split_ratio(&left, &other_left, 0.6));
            state.activate(&left);
            state.apply(&Command::SwapSplit { id: left.clone(), other: right.clone() }).unwrap();
            assert_eq!(state.active_tab, right);
            db.save(&state).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.active_tab, right);
            assert_eq!(state.active_split_ratio(), 0.375);
            assert_eq!(state.split_ratio(&left, &right), 0.625);
            assert_eq!(state.split_ratio(&other_left, &other_right), 0.375);
            state.apply(&Command::Unsplit { keep_right: false }).unwrap();
            state.apply(&Command::Split { id: right.clone(), other: left.clone() }).unwrap();
            assert_eq!(state.active_split_ratio(), 0.5);
            assert_eq!(state.split_ratio(&other_left, &other_right), 0.375);
        }
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn new_tab_upgrades_and_persists_widgets_across_restart() {
        let path = std::env::temp_dir().join(format!("rove-new-tab-{}", uuid::Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let mut legacy = serde_json::to_value(State::default()).unwrap();
            legacy.as_object_mut().unwrap().remove("newTab");
            db.conn.execute("INSERT INTO session(id,json) VALUES(1,?1)", [legacy.to_string()]).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.new_tab.widgets.len(), 1);
            let command: Command = serde_json::from_str(r#"{"type":"newTabUpdate","settings":{"displayName":"Ada","widgets":[{"id":"notes","kind":"notes","size":"small","text":"Keep exploring"},{"id":"github","kind":"github","size":"wide","username":"octocat"}]}}"#).unwrap();
            state.apply(&command).unwrap();
            db.save(&state).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.new_tab.display_name, "Ada");
            assert_eq!(state.new_tab.widgets[0].text.as_deref(), Some("Keep exploring"));
            assert_eq!(state.new_tab.widgets[1].username.as_deref(), Some("octocat"));
            let before = serde_json::to_string(&state.new_tab).unwrap();
            let mut invalid = state.new_tab.clone();
            invalid.widgets[1].id = "notes".into();
            assert!(state.apply(&Command::UpdateNewTab { settings: invalid }).is_err());
            assert_eq!(serde_json::to_string(&state.new_tab).unwrap(), before);
            state.new_tab.widgets.clear();
            db.save(&state).unwrap();
            assert!(db.load().unwrap().new_tab.widgets.is_empty());
        }
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn sidebar_width_upgrades_legacy_sessions_and_survives_restart() {
        let path = std::env::temp_dir().join(format!("rove-sidebar-{}", uuid::Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let mut legacy = serde_json::to_value(State::default()).unwrap();
            legacy.as_object_mut().unwrap().remove("sidebarWidth");
            db.conn.execute("INSERT INTO session(id,json) VALUES(1,?1)", [legacy.to_string()]).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.sidebar_width, None);
            let command: Command = serde_json::from_str(r#"{"type":"sidebarWidth","width":336}"#).unwrap();
            state.apply(&command).unwrap();
            db.save(&state).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let mut state = db.load().unwrap();
            assert_eq!(state.sidebar_width, Some(336.));
            for (input, expected) in [(-100., 192.), (9999., 480.), (300.6, 301.)] {
                state.apply(&Command::SidebarWidth { width: Some(input) }).unwrap();
                assert_eq!(state.sidebar_width, Some(expected));
            }
            assert!(state.apply(&Command::SidebarWidth { width: Some(f64::NAN) }).is_err());
            assert_eq!(state.sidebar_width, Some(301.));
            state.sidebar_width = Some(9999.);
            db.save(&state).unwrap();
            assert_eq!(db.load().unwrap().sidebar_width, Some(480.));
            let reset: Command = serde_json::from_str(r#"{"type":"sidebarWidth","width":null}"#).unwrap();
            state.apply(&reset).unwrap();
            db.save(&state).unwrap();
        }
        assert_eq!(Storage::open(&path).unwrap().load().unwrap().sidebar_width, None);
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn customized_and_empty_favorites_survive_restart() {
        let path = std::env::temp_dir().join(format!("era-favorites-{}", uuid::Uuid::new_v4()));
        {
            let db = Storage::open(&path).unwrap();
            let mut s = State::default();
            s.apply(&Command::SaveFavorite {
                title: "我的文档".into(),
                url: "example.com/guide".into(),
                previous_url: Some(s.favorites[0].url.clone()),
            })
            .unwrap();
            s.apply(&Command::MoveFavorite {
                url: "https://example.com/guide".into(),
                offset: 1,
            })
            .unwrap();
            db.save(&s).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let mut s = db.load().unwrap();
            assert_eq!(s.favorites[1].title, "我的文档");
            assert_eq!(s.favorites[1].url, "https://example.com/guide");
            for url in s
                .favorites
                .iter()
                .map(|f| f.url.clone())
                .collect::<Vec<_>>()
            {
                s.apply(&Command::RemoveFavorite { url }).unwrap();
            }
            db.save(&s).unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            assert!(db.load().unwrap().favorites.is_empty());
        }
        std::fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn download_history_roundtrips_and_skips_broken_rows() {
        use crate::downloads::DownloadState;
        let path = std::env::temp_dir().join(format!("era-downloads-{}", uuid::Uuid::new_v4()));
        let item = |id: &str, started: u64| DownloadItem {
            id: id.into(),
            url: format!("https://example.com/{id}"),
            path: format!("C:\\Downloads\\{id}.bin"),
            filename: format!("{id}.bin"),
            received: 10,
            total: 20,
            state: DownloadState::Finished,
            failure: None,
            started,
            finished: Some(started + 1),
            exists: true,
        };
        {
            let mut db = Storage::open(&path).unwrap();
            db.save_downloads(&[item("newer", 20), item("older", 10)]).unwrap();
            // A row from a future/damaged build must not poison the whole list.
            db.conn
                .execute(
                    "INSERT INTO downloads(id,started,json) VALUES('broken',30,'{not json')",
                    [],
                )
                .unwrap();
        }
        {
            let db = Storage::open(&path).unwrap();
            let restored = db.load_downloads().unwrap();
            assert_eq!(restored.len(), 2);
            assert_eq!(restored[0].id, "newer");
            assert_eq!(restored[1].id, "older");
            let db = Storage::open(&path).unwrap();
            db.conn.execute("DELETE FROM downloads", []).unwrap();
            assert!(db.load_downloads().unwrap().is_empty());
        }
        std::fs::remove_dir_all(path).unwrap();
    }
}
