//! Session-owned names consumed inside the chat screen's current-input update.
use crate::{frame_bridge::{self, Roster, Scope}, suggest_state::Snapshot};
use std::{sync::{Mutex, atomic::{AtomicU64, Ordering}}, time::Instant};

static ONLINE: Mutex<Option<Snapshot<Scope>>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(0);

pub fn reset() {
    if ONLINE.lock().unwrap_or_else(|e| e.into_inner()).take().is_some() {
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn revision() -> u64 { REVISION.load(Ordering::Relaxed) }

/// The native chat module checks the real screen, command permission and search mode first.
/// Reuse names until the bridge publishes another roster; no per-frame profile cloning.
pub fn publish(owner: Scope, roster: Option<Roster>) {
    let mut held = ONLINE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(roster) = roster else {
        if held.take().is_some() { REVISION.fetch_add(1, Ordering::Relaxed); }
        return;
    };
    if let Some(snapshot) = held.as_mut()
        && snapshot.owner == owner && std::sync::Arc::ptr_eq(&snapshot.roster, &roster)
    {
        snapshot.at = Instant::now();
    } else {
        let next = Snapshot::new(owner, roster, Instant::now());
        if held.as_ref().is_none_or(|old| old.owner != next.owner || old.names != next.names) {
            REVISION.fetch_add(1, Ordering::Relaxed);
        }
        *held = Some(next);
    }
}

/// The lower-crate hook has no Host. Public frame-pre/tick establishes its current owner;
/// names additionally expire, so a stopped bridge cannot keep old completions alive.
pub fn nicknames(input: &str) -> Option<(usize, Vec<String>)> {
    let actual = frame_bridge::active_scope();
    let held = ONLINE.lock().ok()?;
    held.as_ref()?.lookup(input, actual.as_ref(), Instant::now(), crate::chat_feed::nickname_suggestions)
}
