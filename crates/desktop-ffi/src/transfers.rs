//! Download state lives outside the manager lock. Each transfer owns its registration.
use super::*;
use std::io;

#[derive(Default)]
pub(super) struct Transfers {
    next: AtomicU64,
    active: Mutex<BTreeMap<u64, Progress>>,
}

struct Progress {
    kind: &'static str,
    done: u64,
    total: u64,
    cancelled: bool,
}

pub(super) struct Transfer<'a> {
    owner: &'a Transfers,
    id: u64,
}

impl Transfers {
    pub(super) fn begin(&self, kind: &'static str, total: u64) -> Result<Transfer<'_>, String> {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if active.values().any(|entry| entry.kind == kind) {
            return Err("a download of this kind is already running".into());
        }
        active.insert(
            id,
            Progress {
                kind,
                total,
                done: 0,
                cancelled: false,
            },
        );
        Ok(Transfer { owner: self, id })
    }

    pub(super) fn snapshot(&self, cancel: Option<u64>) -> Result<Value, String> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(id) = cancel {
            active
                .get_mut(&id)
                .ok_or("download already finished")?
                .cancelled = true;
        }
        let downloads = active
            .iter()
            .map(|(id, entry)| {
                json!({
                    "id": id, "kind": entry.kind, "completed_bytes": entry.done,
                    "total_bytes": entry.total, "cancel_requested": entry.cancelled,
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"downloads": downloads}))
    }
}

impl Transfer<'_> {
    pub(super) fn advance(&self, bytes: u64) -> bool {
        let mut active = self
            .owner
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(entry) = active.get_mut(&self.id) else {
            return false;
        };
        entry.done = entry.done.saturating_add(bytes);
        !entry.cancelled
    }

    // Remove the cancel action atomically with the final cancellation check.
    pub(super) fn finish(&self) -> bool {
        let mut active = self
            .owner
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active
            .remove(&self.id)
            .is_some_and(|entry| !entry.cancelled)
    }
}

impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        let mut active = self
            .owner
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.remove(&self.id);
    }
}

pub(super) struct TrackedWriter<'a, 'b>(pub &'a mut dyn Write, pub &'a Transfer<'b>);

impl Write for TrackedWriter<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.1.advance(0) {
            return Err(io::Error::other("download cancelled"));
        }
        let count = self.0.write(bytes)?;
        self.1.advance(count as u64);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
