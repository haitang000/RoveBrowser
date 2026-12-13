use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

/// Each check and its download share a flag, including events already queued
/// when the user cancels and immediately starts another check.
#[derive(Clone, Debug, Default)]
pub struct UpdateTask(Arc<AtomicBool>);

impl UpdateTask {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn ensure_active(&self) -> Result<(), String> {
        if self.cancelled() { Err("已取消更新。".into()) } else { Ok(()) }
    }
}
