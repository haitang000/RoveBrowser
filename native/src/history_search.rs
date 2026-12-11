//! Address-bar reads use their own connection so WAL writes cannot hold up input.
use crate::storage::{Entry, Storage};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc::{self, Sender},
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
}

impl Request {
    pub fn ticket(&self) -> Option<u64> {
        self.query.ticket
    }
}

pub struct Search {
    sender: Option<Sender<Request>>,
    worker: Option<JoinHandle<()>>,
    pending: VecDeque<Query>,
    running: bool,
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
                let mut storage: Option<Storage> = None;
                for request in receiver {
                    let result = match &storage {
                        Some(db) => db.search(&request.query.text),
                        None => Storage::open_read_only(&path)
                            .and_then(|db| storage.insert(db).search(&request.query.text)),
                    };
                    report(request, result);
                }
            })?;
        Ok(Self {
            sender: Some(sender),
            worker: Some(worker),
            pending: VecDeque::new(),
            running: false,
            revision: 0,
        })
    }

    pub fn submit(&mut self, text: String, ticket: Option<u64>) {
        if ticket.is_some() {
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
        self.running = false;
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
        if self.running {
            return;
        }
        if let (Some(sender), Some(query)) = (&self.sender, self.pending.pop_front()) {
            self.running = sender
                .send(Request {
                    query,
                    revision: self.revision,
                })
                .is_ok();
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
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
        assert!(!search.complete(next()));
        let recent = next();
        assert_eq!(recent.ticket(), None);
        assert!(search.complete(recent));
        let latest = next();
        assert_eq!(latest.ticket(), Some(4));
        assert!(search.complete(latest));

        drop(search);
        drop(db);
        std::fs::remove_dir_all(path).unwrap();
    }
}
