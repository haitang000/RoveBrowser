//! Address-bar reads use their own connection so WAL writes cannot hold up input.
use crate::storage::{Entry, Storage};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
};

#[derive(Debug)]
struct Query {
    text: String,
    ticket: Option<u64>,
}

#[derive(Debug)]
pub struct Request {
    query: Query,
    revision: u64,
    cancelled: Arc<AtomicBool>,
}

impl Request {
    pub fn ticket(&self) -> Option<u64> {
        self.query.ticket
    }
}

#[derive(Default)]
pub struct Search {
    sender: Option<Sender<Request>>,
    worker: Option<JoinHandle<()>>,
    pending: VecDeque<Query>,
    running: Option<(bool, Arc<AtomicBool>)>,
    revision: u64,
}

impl Search {
    pub fn new(
        path: PathBuf,
        report: impl Fn(Request, rusqlite::Result<Vec<Entry>>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = mpsc::channel::<Request>();
        let worker = thread::Builder::new()
            .name("rove-history-search".into())
            .spawn(move || {
                if let Err(error) = Storage::prepare_history_index(&path) {
                    eprintln!("Rove history index unavailable, using recent history scan: {error}");
                }
                let mut storage: Option<Storage> = None;
                for request in receiver {
                    let result = (|| {
                        let db = match &storage {
                            Some(db) => db,
                            None => storage.insert(Storage::open_read_only(&path)?),
                        };
                        let cancelled = request.cancelled.clone();
                        db.conn.progress_handler(
                            1000,
                            Some(move || cancelled.load(Ordering::Relaxed)),
                        )?;
                        db.search(&request.query.text)
                    })();
                    report(request, result);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
            pending: VecDeque::new(),
            running: None,
            revision: 0,
        })
    }

    pub fn submit(&mut self, text: String, ticket: Option<u64>) {
        if ticket.is_some() {
            // Unticketed recent-history requests are independent of typing.
            if let Some((true, cancelled)) = &self.running {
                cancelled.store(true, Ordering::Relaxed);
            }
            self.pending.retain(|query| query.ticket.is_none());
        }
        self.pending.push_back(Query { text, ticket });
        self.pump();
    }

    pub fn invalidate(&mut self) {
        self.revision += 1;
    }

    /// A reader may finish with a snapshot taken before a committed history edit.
    /// Retry that query unless newer input supersedes it.
    pub fn complete(&mut self, request: Request) -> bool {
        self.running = None;
        let superseded =
            request.ticket().is_some() && self.pending.iter().any(|query| query.ticket.is_some());
        let stale = request.revision != self.revision;
        if stale && !superseded {
            self.pending.push_front(request.query);
        }
        self.pump();
        !stale && !superseded
    }

    fn pump(&mut self) {
        if self.running.is_some() {
            return;
        }
        if let (Some(sender), Some(query)) = (&self.sender, self.pending.pop_front()) {
            let cancelled = Arc::new(AtomicBool::new(false));
            let ticketed = query.ticket.is_some();
            if sender
                .send(Request {
                    query,
                    revision: self.revision,
                    cancelled: cancelled.clone(),
                })
                .is_ok()
            {
                self.running = Some((ticketed, cancelled));
            }
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        if let Some((_, cancelled)) = &self.running {
            cancelled.store(true, Ordering::Relaxed);
        }
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn superseded_scan_is_interrupted_and_connection_remains_usable() {
        let path = std::env::temp_dir().join(format!("rove-cancel-{}", uuid::Uuid::new_v4()));
        let db = Storage::open(&path).unwrap();
        db.conn.execute_batch("WITH RECURSIVE x(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM x WHERE i<1000)
            INSERT INTO history(url,title,visited) SELECT 'https://example.test/'||i,'Page '||i,i FROM x").unwrap();
        let (report, results) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let mut search = Search::new(path.clone(), move |request, result| {
            let first = request.ticket().is_none();
            report.send((request, result)).unwrap();
            if first {
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        })
        .unwrap();
        let next = || results.recv_timeout(Duration::from_secs(5)).unwrap();
        search.submit(String::new(), None);
        assert!(search.complete(next().0));
        // Hold the worker until both requests are queued, independent of CPU speed.
        search.submit("zz".into(), Some(1));
        search.submit("Page 999".into(), Some(2));
        release.send(()).unwrap();
        let (old, result) = next();
        assert_eq!(
            result.unwrap_err().sqlite_error_code(),
            Some(rusqlite::ErrorCode::OperationInterrupted)
        );
        assert!(!search.complete(old));
        let (latest, result) = next();
        assert!(search.complete(latest));
        assert_eq!(result.unwrap().len(), 1);
        // Exercise a writer opened before the worker migrated the schema.
        db.visit("Newest page", "https://example.test/new", 1001)
            .unwrap();
        let indexed: i64 = db
            .conn
            .query_row(
                "SELECT count(*) FROM history_fts WHERE history_fts MATCH 'newest'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(indexed, 1);
        drop(search);
        drop(db);
        std::fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn reads_during_write_lock_and_retries_a_stale_result_after_clear() {
        let path =
            std::env::temp_dir().join(format!("rove-history-search-{}", uuid::Uuid::new_v4()));
        let db = Storage::open(&path).unwrap();
        db.visit("First entry", "https://example.com/", 1).unwrap();
        db.conn.execute_batch("BEGIN IMMEDIATE").unwrap();
        let (report, results) = mpsc::channel();
        let mut search = Search::new(path.clone(), move |request, result| {
            let _ = report.send((request, result));
        })
        .unwrap();

        search.submit("entry".into(), Some(1));
        let (request, result) = results.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(result.unwrap().len(), 1);
        db.clear_history().unwrap();
        db.conn.execute_batch("COMMIT").unwrap();
        search.invalidate();

        assert!(!search.complete(request));
        let (request, result) = results.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(request.ticket(), Some(1));
        assert!(result.unwrap().is_empty());
        assert!(search.complete(request));

        search.submit("first".into(), Some(2));
        search.submit("second".into(), Some(3));
        search.submit("".into(), None);
        search.submit("third".into(), Some(4));
        let next = || results.recv_timeout(Duration::from_secs(2)).unwrap().0;
        let obsolete = next();
        assert!(obsolete.cancelled.load(Ordering::Relaxed));
        assert!(!search.complete(obsolete));
        let recent = next();
        assert_eq!(recent.ticket(), None);
        assert!(!recent.cancelled.load(Ordering::Relaxed));
        assert!(search.complete(recent));
        let latest = next();
        assert_eq!(latest.ticket(), Some(4));
        assert!(search.complete(latest));

        drop(search);
        drop(db);
        std::fs::remove_dir_all(path).unwrap();
    }
}
