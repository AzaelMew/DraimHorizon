//! Owned nickname snapshot policy, independent of the game host.
use std::{sync::Arc, time::{Duration, Instant}};

pub const FRESH: Duration = Duration::from_millis(500);
pub type Roster = Arc<Vec<(u128, String)>>;
pub type Nicknames = fn(&str, &[String]) -> Option<(usize, Vec<String>)>;

pub struct Snapshot<T> {
    pub(crate) owner: T,
    pub(crate) at: Instant,
    pub(crate) roster: Roster,
    pub(crate) names: Vec<String>,
}

impl<T: PartialEq> Snapshot<T> {
    pub fn new(owner: T, roster: Roster, at: Instant) -> Self {
        let mut names: Vec<_> = roster.iter().map(|(_, name)| name.clone()).collect();
        names.sort_unstable();
        Self { owner, at, roster, names }
    }

    pub fn lookup(&self, input: &str, actual: Option<&T>, now: Instant, filter: Nicknames) -> Option<(usize, Vec<String>)> {
        if actual != Some(&self.owner) || now.saturating_duration_since(self.at) > FRESH { return None; }
        filter(input, &self.names).filter(|(_, list)| !list.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A caller-supplied filter: the shared chat-feed model tests the real command grammar.
    fn filter(input: &str, names: &[String]) -> Option<(usize, Vec<String>)> {
        let (command, prefix) = input.strip_prefix('/')?.split_once(' ')?;
        if command != "tpa" || prefix.contains(' ') { return None; }
        Some((input.len() - prefix.len(), names.iter().filter(|name|
            name.to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase())).cloned().collect()))
    }

    fn snapshot(now: Instant) -> Snapshot<(&'static str, u128, u64)> {
        let roster = Arc::new(["Mark", "Maria", "Marcus", "Mia", "Zed"]
            .into_iter().enumerate().map(|(i, name)| (i as u128, name.into())).collect());
        Snapshot::new(("first.example", 1, 2), roster, now)
    }

    #[test]
    fn every_keystroke_gets_its_own_fresh_list_and_other_commands_fall_through() {
        let now = Instant::now();
        let s = snapshot(now);
        let actual = Some(&s.owner);
        assert_eq!(s.lookup("/tpa m", actual, now, filter).unwrap().0, 5);
        assert_eq!(s.lookup("/tpa mar", actual, now, filter).unwrap().1, ["Marcus", "Maria", "Mark"]);
        assert_eq!(s.lookup("/tpa mari", actual, now, filter).unwrap().1, ["Maria"]);
        for input in ["/gamemode c", "hello", "/tpa q", "/tpa Mark 100"] {
            assert!(s.lookup(input, actual, now, filter).is_none());
        }
    }

    #[test]
    fn paused_disabled_or_different_account_server_world_never_receive_names() {
        let now = Instant::now();
        let s = snapshot(now);
        assert!(s.lookup("/tpa m", Some(&s.owner), now + FRESH + Duration::from_millis(1), filter).is_none());
        for actual in [Some(("other.example", 1, 2)), Some(("first.example", 9, 2)), Some(("first.example", 1, 8)), None] {
            assert!(s.lookup("/tpa m", actual.as_ref(), now, filter).is_none());
        }
    }

    #[test]
    fn complete_roster_names_beyond_the_gui_cap_are_suggested() {
        let now = Instant::now();
        let roster = Arc::new((0..500).map(|id| (id, format!("Player{id}"))).collect());
        let s = Snapshot::new(1, roster, now);
        assert!(s.lookup("/tpa Player49", Some(&1), now, filter).unwrap().1.contains(&"Player499".into()));
    }
}
