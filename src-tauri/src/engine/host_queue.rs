use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::watch;
use url::Url;

const REQUEST_PACE_MS: u64 = 100;
const MAX_HOST_CONNECTIONS: usize = 16;

/// Derives a normalized `host[:port]` key so downloads from the same server share
/// connection limits and rate-limit cooldowns while distinct hosts remain independent.
pub fn host_key_for_url(url_str: &str) -> String {
    let Ok(parsed) = Url::parse(url_str) else {
        return "default".to_string();
    };
    let Some(host) = parsed.host_str() else {
        return "default".to_string();
    };
    let host_lower = host.to_ascii_lowercase();
    match parsed.port() {
        Some(port) => format!("{host_lower}:{port}"),
        None => host_lower,
    }
}

struct TaskSlotState {
    requested: usize,
    in_flight: usize,
    yielding: usize,
}

struct Waiter {
    ticket: u64,
    task_id: String,
}

struct QueueState {
    in_flight: usize,
    initial_max: usize,
    max_concurrent: usize,
    cooldown_until: Option<Instant>,
    last_reduction_at: Option<Instant>,
    next_launch_at: Instant,
    rate_limit_hits: u32,
    next_ticket: u64,
    active_tasks: HashMap<String, TaskSlotState>,
    waiters: VecDeque<Waiter>,
}

pub struct ConnectionQueue {
    state: Mutex<QueueState>,
    changed_tx: watch::Sender<u64>,
    changed_rx: watch::Receiver<u64>,
}

pub struct QueuePermit {
    queue: Arc<ConnectionQueue>,
    task_id: String,
    yielding: AtomicBool,
}

impl QueuePermit {
    /// Requests a soft yield when this task holds more than its fair share of the
    /// host's connection budget and another task on the same host is waiting.
    pub fn try_begin_yield(&self) -> bool {
        if self.yielding.load(Ordering::Acquire) {
            return true;
        }
        if self.queue.try_begin_yield(&self.task_id) {
            self.yielding.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }
}

impl Drop for QueuePermit {
    fn drop(&mut self) {
        let was_yielding = self.yielding.load(Ordering::Acquire);
        self.queue.release(&self.task_id, was_yielding);
    }
}

struct WaiterGuard<'a> {
    queue: &'a ConnectionQueue,
    ticket: u64,
    active: bool,
}

impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            self.queue.remove_waiter(self.ticket);
        }
    }
}

impl ConnectionQueue {
    pub fn new(max_concurrent: usize) -> Self {
        let (changed_tx, changed_rx) = watch::channel(0u64);
        let initial = max_concurrent.clamp(1, MAX_HOST_CONNECTIONS);
        Self {
            state: Mutex::new(QueueState {
                in_flight: 0,
                initial_max: initial,
                max_concurrent: initial,
                cooldown_until: None,
                last_reduction_at: None,
                next_launch_at: Instant::now(),
                rate_limit_hits: 0,
                next_ticket: 1,
                active_tasks: HashMap::new(),
                waiters: VecDeque::new(),
            }),
            changed_tx,
            changed_rx,
        }
    }

    fn lock_state(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn recompute_initial_max(s: &mut QueueState) {
        let target = s
            .active_tasks
            .values()
            .map(|t| t.requested)
            .max()
            .unwrap_or(1)
            .clamp(1, MAX_HOST_CONNECTIONS);
        s.initial_max = target;
        if s.rate_limit_hits == 0 {
            s.max_concurrent = target;
        } else {
            s.max_concurrent = s.max_concurrent.min(target).max(1);
        }
    }

    pub fn register_task(&self, task_id: &str, requested_connections: usize) {
        let mut s = self.lock_state();
        let requested = requested_connections.clamp(1, MAX_HOST_CONNECTIONS);
        s.active_tasks
            .entry(task_id.to_string())
            .and_modify(|slot| slot.requested = requested)
            .or_insert(TaskSlotState {
                requested,
                in_flight: 0,
                yielding: 0,
            });
        Self::recompute_initial_max(&mut s);
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    pub fn unregister_task(&self, task_id: &str) {
        let mut s = self.lock_state();
        s.waiters.retain(|w| w.task_id != task_id);
        let can_remove = s
            .active_tasks
            .get(task_id)
            .is_some_and(|slot| slot.in_flight == 0);
        if can_remove {
            s.active_tasks.remove(task_id);
        }
        Self::recompute_initial_max(&mut s);
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn remove_waiter(&self, ticket: u64) {
        let mut s = self.lock_state();
        let before = s.waiters.len();
        s.waiters.retain(|w| w.ticket != ticket);
        let removed = s.waiters.len() != before;
        if removed {
            self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
        }
    }

    fn release(&self, task_id: &str, was_yielding: bool) {
        let mut s = self.lock_state();
        s.in_flight = s.in_flight.saturating_sub(1);
        if let Some(slot) = s.active_tasks.get_mut(task_id) {
            slot.in_flight = slot.in_flight.saturating_sub(1);
            if was_yielding {
                slot.yielding = slot.yielding.saturating_sub(1);
            }
        }
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
    }

    fn try_begin_yield(&self, task_id: &str) -> bool {
        let mut s = self.lock_state();
        let active_count = s.active_tasks.len();
        if active_count <= 1 {
            return false;
        }
        let ceil_share = s.max_concurrent.div_ceil(active_count).max(1);
        let has_waiting_peer = s.waiters.iter().any(|w| {
            w.task_id != task_id
                && s.active_tasks
                    .get(&w.task_id)
                    .is_some_and(|peer| peer.in_flight < ceil_share)
        });
        if !has_waiting_peer {
            return false;
        }
        let Some(slot) = s.active_tasks.get_mut(task_id) else {
            return false;
        };
        let effective_in_flight = slot.in_flight.saturating_sub(slot.yielding);
        if effective_in_flight > ceil_share {
            slot.yielding = slot.yielding.saturating_add(1);
            return true;
        }
        false
    }

    pub fn on_segment_completed(&self) {
        let mut s = self.lock_state();
        let cooldown_clear = s
            .cooldown_until
            .map(|cd| Instant::now() >= cd + Duration::from_secs(3))
            .unwrap_or(true);
        if cooldown_clear && s.max_concurrent < s.initial_max {
            s.max_concurrent += 1;
            if s.max_concurrent == s.initial_max {
                s.rate_limit_hits = 0;
            }
            self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
        }
    }

    pub fn on_rate_limited(&self, retry_after_secs: Option<u64>) -> Duration {
        let mut s = self.lock_state();
        let now = Instant::now();
        // Debounce reductions so a single 429 burst across concurrent workers
        // only steps down concurrency once instead of collapsing straight to 1.
        let should_reduce = s
            .last_reduction_at
            .map(|prev| now.duration_since(prev) >= Duration::from_secs(2))
            .unwrap_or(true);
        if should_reduce {
            s.rate_limit_hits = s.rate_limit_hits.saturating_add(1);
            if s.max_concurrent > 1 {
                s.max_concurrent = (s.max_concurrent / 2).max(1);
            }
            s.last_reduction_at = Some(now);
        }

        let hits = s.rate_limit_hits.max(1);
        let cooldown_secs = retry_after_secs
            .map(|secs| secs.clamp(1, 30))
            .unwrap_or_else(|| (3u64 * (1u64 << (hits - 1).min(3))).min(24));
        let delay = Duration::from_secs(cooldown_secs);
        let until = now + delay;
        s.cooldown_until = Some(match s.cooldown_until {
            Some(prev) => prev.max(until),
            None => until,
        });
        self.changed_tx.send_modify(|v| *v = v.wrapping_add(1));
        delay
    }

    fn is_turn_for_waiter(s: &QueueState, task_id: &str, ticket: u64) -> bool {
        let my_in_flight = s
            .active_tasks
            .get(task_id)
            .map(|slot| slot.in_flight)
            .unwrap_or(0);
        // Pick the waiting task with the fewest active connections on this host,
        // breaking ties strictly FIFO by waiter ticket so no segment starves.
        let preferred = s
            .waiters
            .iter()
            .min_by_key(|w| {
                let count = s
                    .active_tasks
                    .get(&w.task_id)
                    .map(|slot| slot.in_flight)
                    .unwrap_or(0);
                (count, w.ticket)
            });
        match preferred {
            Some(best) => (my_in_flight, ticket) <= (
                s.active_tasks
                    .get(&best.task_id)
                    .map(|slot| slot.in_flight)
                    .unwrap_or(0),
                best.ticket,
            ),
            None => true,
        }
    }

    pub async fn acquire(
        self: &Arc<Self>,
        task_id: &str,
        cancel_rx: &mut watch::Receiver<bool>,
        abort_rx: &mut watch::Receiver<bool>,
    ) -> Option<QueuePermit> {
        let ticket = {
            let mut s = self.lock_state();
            let t = s.next_ticket;
            s.next_ticket = s.next_ticket.wrapping_add(1);
            s.waiters.push_back(Waiter {
                ticket: t,
                task_id: task_id.to_string(),
            });
            t
        };
        let mut waiter_guard = WaiterGuard {
            queue: self,
            ticket,
            active: true,
        };
        let mut rx = self.changed_rx.clone();

        loop {
            if *cancel_rx.borrow() || *abort_rx.borrow() {
                return None;
            }

            let wait_for = {
                let mut s = self.lock_state();
                let _ = rx.borrow_and_update();
                let now = Instant::now();
                let earliest = match s.cooldown_until {
                    Some(cd) => cd.max(s.next_launch_at),
                    None => s.next_launch_at,
                };

                let has_slot = s.in_flight < s.max_concurrent;
                let is_ready = now >= earliest;
                let is_my_turn = Self::is_turn_for_waiter(&s, task_id, ticket);

                if has_slot && is_ready && is_my_turn {
                    s.in_flight += 1;
                    s.next_launch_at = now + Duration::from_millis(REQUEST_PACE_MS);
                    s.waiters.retain(|w| w.ticket != ticket);
                    let fallback_requested = s.initial_max;
                    s.active_tasks
                        .entry(task_id.to_string())
                        .or_insert(TaskSlotState {
                            requested: fallback_requested,
                            in_flight: 0,
                            yielding: 0,
                        })
                        .in_flight += 1;
                    waiter_guard.active = false;
                    return Some(QueuePermit {
                        queue: Arc::clone(self),
                        task_id: task_id.to_string(),
                        yielding: AtomicBool::new(false),
                    });
                }

                if has_slot && !is_ready {
                    Some(earliest.saturating_duration_since(now))
                } else {
                    None
                }
            };

            match wait_for {
                Some(duration) => {
                    tokio::select! {
                        _ = tokio::time::sleep(duration) => {}
                        res = rx.changed() => {
                            if res.is_err() {
                                return None;
                            }
                        }
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                return None;
                            }
                        }
                        _ = abort_rx.changed() => {
                            if *abort_rx.borrow() {
                                return None;
                            }
                        }
                    }
                }
                None => {
                    tokio::select! {
                        res = rx.changed() => {
                            if res.is_err() {
                                return None;
                            }
                        }
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                return None;
                            }
                        }
                        _ = abort_rx.changed() => {
                            if *abort_rx.borrow() {
                                return None;
                            }
                        }
                    }
                }
            }
        }
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> (usize, usize, usize) {
        let s = self.lock_state();
        (s.in_flight, s.max_concurrent, s.initial_max)
    }

    #[cfg(test)]
    pub fn task_in_flight(&self, task_id: &str) -> usize {
        self.lock_state()
            .active_tasks
            .get(task_id)
            .map(|slot| slot.in_flight)
            .unwrap_or(0)
    }
}

pub struct TaskHostQueue {
    queue: Arc<ConnectionQueue>,
    task_id: String,
}

impl TaskHostQueue {
    pub fn queue(&self) -> Arc<ConnectionQueue> {
        Arc::clone(&self.queue)
    }
}

impl Drop for TaskHostQueue {
    fn drop(&mut self) {
        self.queue.unregister_task(&self.task_id);
    }
}

#[derive(Default)]
pub struct HostQueueRegistry {
    queues: Mutex<HashMap<String, Arc<ConnectionQueue>>>,
}

impl HostQueueRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_task(
        &self,
        url: &str,
        task_id: &str,
        requested_connections: usize,
    ) -> TaskHostQueue {
        let key = host_key_for_url(url);
        let queue = {
            let mut map = self.queues.lock().unwrap_or_else(|e| e.into_inner());
            let entry = map
                .entry(key)
                .or_insert_with(|| Arc::new(ConnectionQueue::new(requested_connections)));
            Arc::clone(entry)
        };
        queue.register_task(task_id, requested_connections);
        TaskHostQueue {
            queue,
            task_id: task_id.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{host_key_for_url, ConnectionQueue, HostQueueRegistry};
    use std::sync::Arc;
    use tokio::sync::watch;

    #[test]
    fn derives_normalized_host_keys() {
        assert_eq!(
            host_key_for_url("https://FSN1-Speed.Hetzner.com/1GB.bin"),
            "fsn1-speed.hetzner.com"
        );
        assert_eq!(
            host_key_for_url("http://127.0.0.1:8080/a.bin"),
            "127.0.0.1:8080"
        );
        assert_ne!(
            host_key_for_url("http://127.0.0.1:8080/a.bin"),
            host_key_for_url("http://127.0.0.1:8081/a.bin")
        );
    }

    #[tokio::test]
    async fn shares_host_budget_fairly_and_yields_excess_permits() {
        let registry = HostQueueRegistry::new();
        let url = "https://fsn1-speed.hetzner.com/1GB.bin";
        let task_a = registry.register_task(url, "dl-a", 8);
        let queue = task_a.queue();

        let (_c_tx, mut c_rx) = watch::channel(false);
        let (_a_tx, mut a_rx) = watch::channel(false);

        // dl-a fills all 8 host connections.
        let mut a_permits = Vec::new();
        for _ in 0..8 {
            // Reset pacing for deterministic unit test speed.
            {
                let mut s = queue.lock_state();
                s.next_launch_at = std::time::Instant::now();
            }
            a_permits.push(queue.acquire("dl-a", &mut c_rx, &mut a_rx).await.unwrap());
        }
        assert_eq!(queue.snapshot(), (8, 8, 8));

        // dl-b joins the same host and waits for a permit.
        let task_b = registry.register_task(url, "dl-b", 8);
        assert_eq!(queue.snapshot().1, 8, "host cap must stay 8, not 16");
        let b_queue = task_b.queue();
        let mut b_cancel = c_rx.clone();
        let mut b_abort = a_rx.clone();
        let b_handle = tokio::spawn(async move {
            b_queue.acquire("dl-b", &mut b_cancel, &mut b_abort).await
        });
        tokio::task::yield_now().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;

        // Exactly 4 of dl-a's 8 permits should yield (fair share = 4).
        let yielded_count = a_permits.iter().filter(|p| p.try_begin_yield()).count();
        assert_eq!(yielded_count, 4);

        // Drop the 4 yielded permits so dl-b acquires immediately.
        let mut kept = Vec::new();
        for p in a_permits {
            if !p.yielding.load(std::sync::atomic::Ordering::Acquire) {
                kept.push(p);
            }
        }
        assert_eq!(kept.len(), 4);
        assert_eq!(queue.task_in_flight("dl-a"), 4);

        let b_permit = b_handle.await.unwrap().expect("dl-b should acquire yielded slot");
        assert_eq!(queue.task_in_flight("dl-b"), 1);
        drop(b_permit);
        drop(kept);
        drop(task_b);
        drop(task_a);
    }

    #[test]
    fn rate_limit_reduces_shared_host_concurrency_with_debounce() {
        let queue = Arc::new(ConnectionQueue::new(8));
        queue.register_task("dl-a", 8);
        let delay = queue.on_rate_limited(Some(1));
        assert_eq!(delay, std::time::Duration::from_secs(1));
        assert_eq!(queue.snapshot().1, 4);

        // Second immediate 429 in same burst is debounced.
        let _ = queue.on_rate_limited(Some(2));
        assert_eq!(queue.snapshot().1, 4);
    }

    #[tokio::test]
    async fn cancelling_preferred_waiter_wakes_secondary_waiter() {
        let queue = Arc::new(ConnectionQueue::new(1));
        queue.register_task("dl-1", 1);
        queue.register_task("dl-2", 1);

        // Hold the sole slot briefly so both tasks enter the waiter queue.
        let (hold_cancel_tx, mut hold_cancel_rx) = watch::channel(false);
        let (_hold_abort_tx, mut hold_abort_rx) = watch::channel(false);
        let holder = queue
            .acquire("dl-holder", &mut hold_cancel_rx, &mut hold_abort_rx)
            .await
            .unwrap();

        let (c1_tx, mut c1_rx) = watch::channel(false);
        let (_a1_tx, mut a1_rx) = watch::channel(false);
        let q1 = Arc::clone(&queue);
        let w1 = tokio::spawn(async move { q1.acquire("dl-1", &mut c1_rx, &mut a1_rx).await });
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;

        let (_c2_tx, mut c2_rx) = watch::channel(false);
        let (_a2_tx, mut a2_rx) = watch::channel(false);
        let q2 = Arc::clone(&queue);
        let w2 = tokio::spawn(async move { q2.acquire("dl-2", &mut c2_rx, &mut a2_rx).await });
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;

        // Release holder and cancel preferred waiter w1; w2 must wake and acquire.
        drop(holder);
        let _ = hold_cancel_tx.send(true);
        let _ = c1_tx.send(true);
        assert!(w1.await.unwrap().is_none());

        let p2 = tokio::time::timeout(std::time::Duration::from_secs(1), w2)
            .await
            .expect("secondary waiter must not stall")
            .unwrap()
            .expect("secondary waiter should acquire permit");
        drop(p2);
    }
}
