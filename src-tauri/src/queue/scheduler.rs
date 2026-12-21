use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedDownload {
    pub id: String,
    pub run_id: u64,
}

#[derive(Default)]
struct SchedulerInner {
    active: HashMap<String, u64>,
    pending: VecDeque<QueuedDownload>,
}

/// Manages concurrent active download slots and a FIFO pending queue.
#[derive(Default)]
pub struct QueueScheduler {
    inner: Mutex<SchedulerInner>,
}

impl QueueScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a download to the back of the FIFO queue, replacing any existing pending
    /// entry for the same task ID so repeated resumes do not queue twice.
    pub fn enqueue(&self, id: String, run_id: u64) {
        let mut inner = self.lock_inner();
        inner.pending.retain(|entry| entry.id != id);
        inner.pending.push_back(QueuedDownload { id, run_id });
    }

    /// Removes a task from the pending queue. Returns `true` if a pending entry was removed.
    pub fn remove_pending(&self, id: &str) -> bool {
        let mut inner = self.lock_inner();
        let before = inner.pending.len();
        inner.pending.retain(|entry| entry.id != id);
        inner.pending.len() != before
    }

    /// Pops the next pending download and reserves an active slot when under `max_concurrent`.
    pub fn pop_next_if_capacity(&self, max_concurrent: usize) -> Option<QueuedDownload> {
        let mut inner = self.lock_inner();
        let limit = max_concurrent.max(1);
        let has_capacity = inner.active.len() < limit;
        if !has_capacity {
            return None;
        }
        let entry = inner.pending.pop_front()?;
        inner.active.insert(entry.id.clone(), entry.run_id);
        Some(entry)
    }

    /// Releases an active slot only if `run_id` still owns it.
    pub fn release(&self, id: &str, run_id: u64) {
        let mut inner = self.lock_inner();
        let is_owner = inner.active.get(id).copied() == Some(run_id);
        if is_owner {
            inner.active.remove(id);
        }
    }

    pub fn active_count(&self) -> usize {
        self.lock_inner().active.len()
    }

    pub fn pending_count(&self) -> usize {
        self.lock_inner().pending.len()
    }

    fn lock_inner(&self) -> MutexGuard<'_, SchedulerInner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::{QueueScheduler, QueuedDownload};

    #[test]
    fn enforces_max_concurrent_limit_and_promotes_fifo() {
        let scheduler = QueueScheduler::new();
        scheduler.enqueue("dl-1".to_string(), 1);
        scheduler.enqueue("dl-2".to_string(), 2);
        scheduler.enqueue("dl-3".to_string(), 3);

        let first = scheduler.pop_next_if_capacity(2).unwrap();
        let second = scheduler.pop_next_if_capacity(2).unwrap();
        assert_eq!(first, QueuedDownload { id: "dl-1".to_string(), run_id: 1 });
        assert_eq!(second, QueuedDownload { id: "dl-2".to_string(), run_id: 2 });
        assert!(scheduler.pop_next_if_capacity(2).is_none());
        assert_eq!(scheduler.active_count(), 2);
        assert_eq!(scheduler.pending_count(), 1);

        // Stale run release must not free slot owned by newer run.
        scheduler.release("dl-1", 99);
        assert_eq!(scheduler.active_count(), 2);
        assert!(scheduler.pop_next_if_capacity(2).is_none());

        scheduler.release("dl-1", 1);
        let third = scheduler.pop_next_if_capacity(2).unwrap();
        assert_eq!(third, QueuedDownload { id: "dl-3".to_string(), run_id: 3 });
        assert_eq!(scheduler.active_count(), 2);
        assert_eq!(scheduler.pending_count(), 0);
    }

    #[test]
    fn deduplicates_pending_entries_and_supports_cancel_removal() {
        let scheduler = QueueScheduler::new();
        scheduler.enqueue("dl-1".to_string(), 1);
        scheduler.enqueue("dl-2".to_string(), 2);
        scheduler.enqueue("dl-1".to_string(), 5);
        assert_eq!(scheduler.pending_count(), 2);

        assert!(scheduler.remove_pending("dl-2"));
        assert!(!scheduler.remove_pending("dl-2"));

        let next = scheduler.pop_next_if_capacity(1).unwrap();
        assert_eq!(next, QueuedDownload { id: "dl-1".to_string(), run_id: 5 });
    }

    #[test]
    fn allows_promotion_when_max_concurrent_increases() {
        let scheduler = QueueScheduler::new();
        scheduler.enqueue("dl-1".to_string(), 1);
        scheduler.enqueue("dl-2".to_string(), 2);

        assert!(scheduler.pop_next_if_capacity(1).is_some());
        assert!(scheduler.pop_next_if_capacity(1).is_none());
        assert!(scheduler.pop_next_if_capacity(2).is_some());
        assert_eq!(scheduler.active_count(), 2);
    }
}
