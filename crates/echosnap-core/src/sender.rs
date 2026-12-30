use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::sync::watch;

use crate::models::SendSettings;
use crate::validation::sanitize_phrase;

/// Builds the ordered list of chat payloads to dispatch.
///
/// Supports whole-message mode or per-character mode, prepending `/all ` (or the
/// user's configured prefix) cleanly without injecting NUL bytes.
pub fn build_send_chunks(text: &str, settings: &SendSettings) -> Vec<String> {
    let cleaned = sanitize_phrase(text);
    if cleaned.is_empty() {
        return Vec::new();
    }

    let prefix = if settings.is_all_chat {
        settings.all_chat_prefix.as_str()
    } else {
        settings.chat_prefix.as_str()
    };

    if settings.is_per_word {
        cleaned
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| format!("{prefix}{c}"))
            .collect()
    } else {
        vec![format!("{prefix}{cleaned}")]
    }
}

/// Coordinates single-flight sending, cooldown debouncing, and emergency stop
/// (including cancelling in-flight async OCR/AI requests via `cancel_watch`).
#[derive(Clone)]
pub struct SendCoordinator {
    busy: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    cancel_epoch: Arc<AtomicU64>,
    cancel_tx: watch::Sender<u64>,
    last_finished: Arc<Mutex<Option<Instant>>>,
}

impl Default for SendCoordinator {
    fn default() -> Self {
        let (cancel_tx, _) = watch::channel(0u64);
        Self {
            busy: Arc::new(AtomicBool::new(false)),
            cancel: Arc::new(AtomicBool::new(false)),
            cancel_epoch: Arc::new(AtomicU64::new(0)),
            cancel_tx,
            last_finished: Arc::new(Mutex::new(None)),
        }
    }
}

pub struct SendGuard {
    coordinator: SendCoordinator,
}

impl Drop for SendGuard {
    fn drop(&mut self) {
        *self.coordinator.last_finished.lock() = Some(Instant::now());
        self.coordinator.cancel.store(false, Ordering::SeqCst);
        self.coordinator.busy.store(false, Ordering::SeqCst);
    }
}

impl SendCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Snapshot current cancellation generation before launching an async AI job.
    pub fn cancel_snapshot(&self) -> (u64, watch::Receiver<u64>) {
        let epoch = self.cancel_epoch.load(Ordering::SeqCst);
        (epoch, self.cancel_tx.subscribe())
    }

    pub fn request_stop(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let next = self.cancel_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let _ = self.cancel_tx.send(next);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn is_epoch_cancelled(&self, expected_epoch: u64) -> bool {
        self.cancel_epoch.load(Ordering::SeqCst) != expected_epoch
    }

    /// Tries to acquire exclusive sending right, enforcing `cooldown_ms`.
    pub fn try_acquire(&self, cooldown_ms: u64) -> Option<SendGuard> {
        if let Some(last) = *self.last_finished.lock() {
            if last.elapsed() < Duration::from_millis(cooldown_ms) {
                return None;
            }
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            self.cancel.store(false, Ordering::SeqCst);
            Some(SendGuard {
                coordinator: self.clone(),
            })
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_whole_and_per_word_chunks() {
        let mut s = SendSettings::default();
        s.is_all_chat = true;
        assert_eq!(build_send_chunks("你好 世界", &s), vec!["/all 你好 世界"]);

        s.is_per_word = true;
        assert_eq!(
            build_send_chunks("稳 住", &s),
            vec!["/all 稳", "/all 住"]
        );
    }

    #[test]
    fn coordinator_blocks_reentry_and_honors_cancel() {
        let coord = SendCoordinator::new();
        let guard = coord.try_acquire(0).expect("first acquire should succeed");
        assert!(coord.try_acquire(0).is_none());
        coord.request_stop();
        assert!(coord.is_cancelled());
        drop(guard);
        assert!(!coord.is_busy());
        assert!(!coord.is_cancelled());
    }
}
