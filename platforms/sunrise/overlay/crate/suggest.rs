//! Session-owned names consumed inside the chat screen's current-input update.
use crate::frame_bridge::{self, Roster, Scope};
use std::{sync::{Mutex, atomic::{AtomicU64, Ordering}}, time::{Duration, Instant}};

const FRESH: Duration = Duration::from_millis(500);
static ONLINE: Mutex<Option<Snapshot>> = Mutex::new(None);
static REVISION: AtomicU64 = AtomicU64::new(0);

struct Snapshot {
    owner: Scope,
    at: Instant,
    roster: Roster,
    names: Vec<String>,
}

impl Snapshot {
    fn new(owner: Scope, roster: Roster, at: Instant) -> Self {
        let mut names: Vec<_> = roster.iter().map(|(_, name)| name.clone()).collect();
        names.sort_unstable();
        Self { owner, at, roster, names }
    }

    fn lookup(&self, input: &str, actual: Option<&Scope>, now: Instant) -> Option<(usize, Vec<String>)> {
        if actual != Some(&self.owner) || now.saturating_duration_since(self.at) > FRESH { return None; }
        crate::chat_feed::nickname_suggestions(input, &self.names).filter(|(_, list)| !list.is_empty())
    }
}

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
    held.as_ref()?.lookup(input, actual.as_ref(), Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(uuid: u128, epoch: u64) -> Scope {
        Scope { address: "first.example".into(), uuid, epoch }
    }

    fn snapshot(now: Instant) -> Snapshot {
        let roster = std::sync::Arc::new(["Mark", "Maria", "Marcus", "Mia", "Zed"]
            .into_iter().enumerate().map(|(i, name)| (i as u128, name.into())).collect());
        Snapshot::new(owner(1, 2), roster, now)
    }

    #[test]
    fn every_keystroke_gets_its_own_fresh_list_and_other_commands_fall_through() {
        let now = Instant::now();
        let s = snapshot(now);
        let actual = Some(&s.owner);
        assert_eq!(s.lookup("/tpa m", actual, now).unwrap().0, 5);
        assert_eq!(s.lookup("/tpa mar", actual, now).unwrap().1, ["Marcus", "Maria", "Mark"]);
        assert_eq!(s.lookup("/pay mari", actual, now).unwrap().1, ["Maria"]);
        for input in ["/gamemode c", "hello", "/tpa q", "/pay Mark 100"] {
            assert!(s.lookup(input, actual, now).is_none());
        }
    }

    #[test]
    fn paused_disabled_or_different_account_server_world_never_receive_names() {
        let now = Instant::now();
        let s = snapshot(now);
        assert!(s.lookup("/tpa m", Some(&s.owner), now + FRESH + Duration::from_millis(1)).is_none());
        let mut other = owner(1, 2); other.address = "other.example".into();
        for actual in [Some(other), Some(owner(9, 2)), Some(owner(1, 8)), None] {
            assert!(s.lookup("/tpa m", actual.as_ref(), now).is_none());
        }
    }

    #[test]
    fn complete_roster_names_beyond_the_gui_cap_are_suggested() {
        let now = Instant::now();
        let roster = std::sync::Arc::new((0..500).map(|id| (id, format!("Player{id}"))).collect());
        let s = Snapshot::new(owner(1, 2), roster, now);
        assert!(s.lookup("/tpa Player49", Some(&s.owner), now).unwrap().1.contains(&"Player499".into()));
    }
}
