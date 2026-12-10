//! Bounded `console.*` log collector shared between JS host callbacks and execution output.

use std::sync::{Arc, Mutex};

use crate::runtime::{ConsoleEntry, ConsoleLevel};

/// Thread-safe, bounded collector for `console.log/info/warn/error/debug` messages.
#[derive(Debug, Clone)]
pub struct ConsoleCollector {
    inner: Arc<Mutex<CollectorState>>,
    max_entries: usize,
    max_bytes: usize,
}

#[derive(Debug, Default)]
struct CollectorState {
    entries: Vec<ConsoleEntry>,
    total_bytes: usize,
    truncated: bool,
}

impl ConsoleCollector {
    /// Creates a new [`ConsoleCollector`] with explicit entry count and UTF-8 byte limits.
    #[must_use]
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self { inner: Arc::new(Mutex::new(CollectorState::default())), max_entries, max_bytes }
    }

    /// Appends a formatted log entry, truncating gracefully once limits are reached.
    pub fn push(&self, level: ConsoleLevel, message: String) {
        let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

        if guard.truncated {
            return;
        }

        if guard.entries.len() >= self.max_entries {
            guard.truncated = true;
            return;
        }

        let remaining = self.max_bytes.saturating_sub(guard.total_bytes);
        if remaining == 0 {
            guard.truncated = true;
            return;
        }

        if message.len() > remaining {
            let mut end = remaining;
            while end > 0 && !message.is_char_boundary(end) {
                end -= 1;
            }
            let clipped = format!("{}... [truncated]", &message[..end]);
            guard.total_bytes = self.max_bytes;
            guard.entries.push(ConsoleEntry { level, message: clipped });
            guard.truncated = true;
            return;
        }

        guard.total_bytes += message.len();
        guard.entries.push(ConsoleEntry { level, message });
    }

    /// Snapshots all captured entries and the truncation flag.
    #[must_use]
    pub fn snapshot(&self) -> (Vec<ConsoleEntry>, bool) {
        let guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (guard.entries.clone(), guard.truncated)
    }
}
