use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::watch;

const BURST_WINDOW_SECS: f64 = 0.1;
const MAX_BURST_BYTES: f64 = 64.0 * 1024.0;

fn normalize_rate(rate_bps: Option<u64>) -> u64 {
    rate_bps.unwrap_or(0)
}

fn burst_capacity(rate_bps: u64) -> f64 {
    if rate_bps == 0 {
        return 0.0;
    }
    (rate_bps as f64 * BURST_WINDOW_SECS).min(MAX_BURST_BYTES)
}

struct LimiterState {
    rate_bps: u64,
    tokens: f64,
    last_refill: Instant,
    generation: u64,
}

/// Debt-based async token-bucket rate limiter supporting dynamic rate updates.
/// A `rate_bps` of `0` represents unlimited bandwidth.
pub struct TokenBucketLimiter {
    rate_atomic: AtomicU64,
    state: Mutex<LimiterState>,
    changed_tx: watch::Sender<u64>,
}

impl TokenBucketLimiter {
    pub fn new(rate_bps: Option<u64>) -> Self {
        let normalized = normalize_rate(rate_bps);
        let (changed_tx, _) = watch::channel(0u64);
        Self {
            rate_atomic: AtomicU64::new(normalized),
            state: Mutex::new(LimiterState {
                rate_bps: normalized,
                tokens: 0.0,
                last_refill: Instant::now(),
                generation: 0,
            }),
            changed_tx,
        }
    }

    pub fn rate_bps(&self) -> Option<u64> {
        let rate = self.rate_atomic.load(Ordering::Relaxed);
        (rate > 0).then_some(rate)
    }

    /// Updates the rate cap immediately, clamping any accumulated token debt or credit
    /// to the new burst bounds and waking sleeping waiters.
    pub fn set_rate(&self, rate_bps: Option<u64>) {
        let normalized = normalize_rate(rate_bps);
        let next_gen = {
            let mut state = self.lock_state();
            let now = Instant::now();
            Self::refill(&mut state, now);
            state.rate_bps = normalized;
            if normalized == 0 {
                state.tokens = 0.0;
            } else {
                let cap = burst_capacity(normalized);
                state.tokens = state.tokens.clamp(-cap, cap);
            }
            state.generation = state.generation.wrapping_add(1);
            self.rate_atomic.store(normalized, Ordering::Release);
            state.generation
        };
        let _ = self.changed_tx.send(next_gen);
    }

    /// Reserves `bytes` from the bucket and returns how long the caller must wait.
    pub fn reserve(&self, bytes: u64) -> Duration {
        if bytes == 0 || self.rate_atomic.load(Ordering::Acquire) == 0 {
            return Duration::ZERO;
        }
        let mut state = self.lock_state();
        if state.rate_bps == 0 {
            return Duration::ZERO;
        }
        Self::refill(&mut state, Instant::now());
        state.tokens -= bytes as f64;
        if state.tokens >= 0.0 {
            Duration::ZERO
        } else {
            Duration::from_secs_f64((-state.tokens) / state.rate_bps as f64)
        }
    }

    pub fn subscribe_changes(&self) -> watch::Receiver<u64> {
        self.changed_tx.subscribe()
    }

    fn refill(state: &mut LimiterState, now: Instant) {
        let elapsed = now.duration_since(state.last_refill).as_secs_f64();
        state.last_refill = now;
        if state.rate_bps == 0 || elapsed <= 0.0 {
            return;
        }
        let cap = burst_capacity(state.rate_bps);
        state.tokens = (state.tokens + elapsed * state.rate_bps as f64).min(cap);
    }

    fn lock_state(&self) -> MutexGuard<'_, LimiterState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Applies both the global and optional per-download rate limiters without double-waiting
/// when both caps are equal. Returns `false` if cancelled or aborted while waiting.
pub async fn acquire_rate_limit(
    global: &TokenBucketLimiter,
    task: Option<&TokenBucketLimiter>,
    bytes: u64,
    cancel_rx: &mut watch::Receiver<bool>,
    abort_rx: &mut watch::Receiver<bool>,
) -> bool {
    let is_stopped = *cancel_rx.borrow() || *abort_rx.borrow();
    if is_stopped {
        return false;
    }

    let global_wait = global.reserve(bytes);
    let task_wait = task.map(|limiter| limiter.reserve(bytes)).unwrap_or(Duration::ZERO);
    let wait = global_wait.max(task_wait);
    if wait.is_zero() {
        return true;
    }

    let mut global_changed = global.subscribe_changes();
    let sleep = tokio::time::sleep(wait);
    tokio::pin!(sleep);

    loop {
        if *cancel_rx.borrow() || *abort_rx.borrow() {
            return false;
        }
        tokio::select! {
            _ = &mut sleep => return true,
            _ = global_changed.changed() => {
                // Only abort the wait early if the global limiter was the binding cap.
                if global_wait >= task_wait {
                    return true;
                }
            }
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return false;
                }
            }
            _ = abort_rx.changed() => {
                if *abort_rx.borrow() {
                    return false;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{acquire_rate_limit, TokenBucketLimiter};
    use std::time::{Duration, Instant};
    use tokio::sync::watch;

    #[test]
    fn unlimited_limiter_returns_zero_wait() {
        let limiter = TokenBucketLimiter::new(None);
        assert_eq!(limiter.rate_bps(), None);
        assert_eq!(limiter.reserve(1024 * 1024), Duration::ZERO);

        limiter.set_rate(Some(0));
        assert_eq!(limiter.rate_bps(), None);
        assert_eq!(limiter.reserve(1024 * 1024), Duration::ZERO);
    }

    #[test]
    fn debt_based_reservation_paces_exact_rate() {
        let limiter = TokenBucketLimiter::new(Some(100_000));
        let first = limiter.reserve(50_000);
        let second = limiter.reserve(50_000);

        let first_ms = first.as_secs_f64() * 1000.0;
        let second_ms = second.as_secs_f64() * 1000.0;
        assert!((first_ms - 500.0).abs() < 40.0, "first_ms={first_ms}");
        assert!((second_ms - 1000.0).abs() < 40.0, "second_ms={second_ms}");
    }

    #[tokio::test]
    async fn set_rate_unlimited_wakes_waiting_acquire_immediately() {
        let global = TokenBucketLimiter::new(Some(100));
        let (_cancel_tx, mut cancel_rx) = watch::channel(false);
        let (_abort_tx, mut abort_rx) = watch::channel(false);

        let started = Instant::now();
        let global_arc = std::sync::Arc::new(global);
        let updater = std::sync::Arc::clone(&global_arc);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            updater.set_rate(None);
        });

        let allowed = acquire_rate_limit(&global_arc, None, 1_000, &mut cancel_rx, &mut abort_rx).await;
        assert!(allowed);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn acquire_returns_false_immediately_when_cancelled() {
        let global = TokenBucketLimiter::new(Some(10));
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let (_abort_tx, mut abort_rx) = watch::channel(false);

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            let _ = cancel_tx.send(true);
        });

        let started = Instant::now();
        let allowed = acquire_rate_limit(&global, None, 1_000, &mut cancel_rx, &mut abort_rx).await;
        assert!(!allowed);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn dual_limiter_does_not_double_wait_when_caps_match() {
        let global = TokenBucketLimiter::new(Some(100_000));
        let task = TokenBucketLimiter::new(Some(100_000));
        let (_cancel_tx, mut cancel_rx) = watch::channel(false);
        let (_abort_tx, mut abort_rx) = watch::channel(false);

        let started = Instant::now();
        let allowed =
            acquire_rate_limit(&global, Some(&task), 20_000, &mut cancel_rx, &mut abort_rx).await;
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        assert!(allowed);
        // Should be ~200 ms, not ~400 ms.
        assert!(elapsed_ms >= 160.0 && elapsed_ms < 320.0, "elapsed_ms={elapsed_ms}");
    }
}
