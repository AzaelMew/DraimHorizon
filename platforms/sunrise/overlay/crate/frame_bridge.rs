//! Owned frame samples and session-bound deferred operations. No game pointer crosses this boundary.
use mod_api::ClientHost;
use std::{collections::VecDeque, sync::{Arc, Mutex}, time::{Duration, Instant}};

const ID: &str = "draimhorizon";
pub const COMMAND_LIMIT: usize = 4;
pub const COMMAND_UNITS: usize = 255;
const MAX_AGE: Duration = Duration::from_millis(500);
pub const ROSTER_LIMIT: usize = 2048;
const ROSTER_EVERY: Duration = Duration::from_millis(200);
pub type Roster = Arc<Vec<(u128, String)>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub address: String,
    pub uuid: u128,
    /// A reconnect to the same server/account still invalidates work from the previous world.
    pub epoch: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub scope: Scope,
    pub position: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub dimension: String,
    pub tick: u64,
    pub world_partial_tick: f32,
    pub partial_tick: f32,
}

pub struct Operation {
    pub scope: Scope,
    pub command: String,
}

#[derive(Default)]
struct Bridge {
    active: Option<Scope>,
    sample: Option<(Instant, Snapshot)>,
    commands: VecDeque<(Instant, Operation)>,
    roster: Option<(Instant, Scope, Roster)>,
    roster_checked: Option<Instant>,
}

impl Bridge {
    fn observe(&mut self, current: Option<Scope>) {
        if self.active != current {
            self.active = current;
            self.commands.clear();
            self.sample = None;
            self.roster = None;
            self.roster_checked = None;
        }
    }

    fn queue(&mut self, current: Option<Scope>, command: &str, now: Instant) -> bool {
        self.commands.retain(|(at, _)| now.saturating_duration_since(*at) <= MAX_AGE);
        let Some(scope) = current.filter(|scope| self.active.as_ref() == Some(scope)) else { return false; };
        if !valid_command(command) || self.commands.len() >= COMMAND_LIMIT { return false; }
        self.commands.push_back((now, Operation { scope, command: command.to_owned() }));
        true
    }

    fn take(&mut self, actual: Option<&Scope>, now: Instant) -> Option<Operation> {
        if actual.is_none() || actual != self.active.as_ref() {
            self.observe(None);
            return None;
        }
        while let Some((at, operation)) = self.commands.pop_front() {
            if now.saturating_duration_since(at) <= MAX_AGE && Some(&operation.scope) == actual {
                return Some(operation);
            }
        }
        None
    }

    fn read(&self, current: Option<&Scope>, now: Instant) -> Option<Snapshot> {
        let (at, sample) = self.sample.as_ref()?;
        (current == Some(&sample.scope) && current == self.active.as_ref()
            && now.saturating_duration_since(*at) <= MAX_AGE).then(|| sample.clone())
    }

    fn roster_due(&mut self, actual: &Scope, now: Instant) -> bool {
        if self.active.as_ref() != Some(actual)
            || self.roster_checked.is_some_and(|at| now.saturating_duration_since(at) < ROSTER_EVERY)
        { return false; }
        self.roster_checked = Some(now);
        true
    }

    fn publish_roster(&mut self, actual: &Scope, rows: Option<Vec<(u128, String)>>, now: Instant) {
        if self.active.as_ref() != Some(actual) { return; }
        self.roster = rows.filter(|rows| rows.len() <= ROSTER_LIMIT
            && rows.iter().all(|(_, name)| !name.is_empty() && name.len() <= 16
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')))
            .map(|rows| (now, actual.clone(), Arc::new(rows)));
    }

    fn read_roster(&self, actual: Option<&Scope>, now: Instant) -> Option<Roster> {
        let (at, owner, rows) = self.roster.as_ref()?;
        (actual == Some(owner) && actual == self.active.as_ref()
            && now.saturating_duration_since(*at) <= MAX_AGE).then(|| rows.clone())
    }
}

static BRIDGE: Mutex<Bridge> = Mutex::new(Bridge {
    active: None, sample: None, commands: VecDeque::new(),
    roster: None, roster_checked: None,
});

fn bridge<T>(f: impl FnOnce(&mut Bridge) -> T) -> T {
    f(&mut BRIDGE.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn scope(host: &dyn ClientHost) -> Option<Scope> {
    if !host.on(ID) { return None; }
    let server = host.client_session().client_server()?;
    let address = server.address?;
    if server.integrated_local || address.is_empty() { return None; }
    let player = host.local_player()?;
    Some(Scope { address: address.to_ascii_lowercase(), uuid: player.uuid(), epoch: player.entity().epoch().get() })
}

pub fn tick(host: &dyn ClientHost) {
    let current = scope(host);
    bridge(|b| b.observe(current));
}
pub fn reset() { bridge(|b| *b = Bridge::default()); }

pub fn valid_command(command: &str) -> bool {
    !command.is_empty() && !command.starts_with('/') && !command.chars().any(char::is_control)
        && command.encode_utf16().count() <= COMMAND_UNITS
}

/// A user/controller requests an operation during its own public event, never from drawing.
pub fn queue_command(host: &dyn ClientHost, command: &str) -> bool {
    let current = scope(host);
    bridge(|b| b.queue(current, command, Instant::now()))
}

/// Native callers recompute `actual` from the game immediately before executing. The lock is
/// released before calling into the game, whose command hooks may re-enter this module.
pub fn take_operation(actual: Option<&Scope>) -> Option<Operation> {
    bridge(|b| b.take(actual, Instant::now()))
}

pub fn publish(sample: Option<Snapshot>) {
    bridge(|b| {
        let Some(sample) = sample.filter(|s| s.position.iter().all(|v| v.is_finite())
            && s.yaw.is_finite() && s.pitch.is_finite()
            && s.partial_tick.is_finite() && s.world_partial_tick.is_finite()) else {
            b.observe(None);
            b.sample = None;
            return;
        };
        if b.active.as_ref() != Some(&sample.scope) {
            b.observe(None);
            return;
        }
        b.sample = Some((Instant::now(), sample));
    });
}

/// Consumers must provide the current public host; a retained frame is never authority.
pub fn snapshot(host: &dyn ClientHost) -> Option<Snapshot> {
    let current = scope(host);
    bridge(|b| b.read(current.as_ref(), Instant::now()))
}

/// Native callers copy the complete server roster at most five times a second.
pub fn roster_due(actual: &Scope) -> bool {
    bridge(|b| b.roster_due(actual, Instant::now()))
}

pub fn publish_roster(actual: &Scope, rows: Option<Vec<(u128, String)>>) {
    bridge(|b| b.publish_roster(actual, rows, Instant::now()));
}

/// A recent owned roster is discovery metadata, never a peer-key trust decision.
pub fn roster(host: &dyn ClientHost) -> Option<Roster> {
    let actual = scope(host);
    bridge(|b| b.read_roster(actual.as_ref(), Instant::now()))
}

/// Read-only identity for lower-crate callbacks; public tick and frame-pre refresh it.
pub fn active_scope() -> Option<Scope> { bridge(|b| b.active.clone()) }

pub fn roster_for(actual: &Scope) -> Option<Roster> {
    bridge(|b| b.read_roster(Some(actual), Instant::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(address: &str, uuid: u128, epoch: u64) -> Scope {
        Scope { address: address.into(), uuid, epoch }
    }

    #[test]
    fn complete_rosters_exceed_tab_rows_but_expire_and_never_cross_sessions() {
        let a = scope("first.example", 1, 1);
        let now = Instant::now();
        let mut b = Bridge::default();
        b.observe(Some(a.clone()));
        assert!(b.roster_due(&a, now));
        assert!(!b.roster_due(&a, now + Duration::from_millis(199)));
        let rows: Vec<_> = (0..500).map(|id| (id, format!("Player{id}"))).collect();
        b.publish_roster(&a, Some(rows.clone()), now);
        assert_eq!(&*b.read_roster(Some(&a), now).unwrap(), &rows);
        assert!(b.read_roster(Some(&a), now + MAX_AGE + Duration::from_millis(1)).is_none());
        for other in [scope("other.example", 1, 1), scope("first.example", 2, 1), scope("first.example", 1, 2)] {
            assert!(b.read_roster(Some(&other), now).is_none());
        }
        b.publish_roster(&a, Some(vec![(1, "x".repeat(17))]), now);
        assert!(b.read_roster(Some(&a), now).is_none());
        b.publish_roster(&a, Some(vec![(1, "Player".into()); ROSTER_LIMIT + 1]), now);
        assert!(b.read_roster(Some(&a), now).is_none(), "never present a truncated roster as complete");
        b.publish_roster(&a, Some(rows), now);
        b.observe(None);
        assert!(b.read_roster(Some(&a), now).is_none());
    }

    #[test]
    fn execution_rechecks_account_server_epoch_and_enabled_state() {
        let a = scope("first.example", 1, 1);
        for actual in [Some(scope("other.example", 1, 1)), Some(scope("first.example", 2, 1)),
                       Some(scope("first.example", 1, 2)), None] {
            let mut b = Bridge::default();
            b.observe(Some(a.clone()));
            assert!(b.queue(Some(a.clone()), "claims", Instant::now()));
            // No intervening public tick is needed to reject a changed execution context.
            assert!(b.take(actual.as_ref(), Instant::now()).is_none());
            assert!(b.commands.is_empty());
            assert!(b.active.is_none());
        }
    }

    #[test]
    fn command_bounds_expiry_and_reentrant_work_are_preserved() {
        let a = scope("first.example", 1, 1);
        let mut b = Bridge::default();
        let now = Instant::now();
        b.observe(Some(a.clone()));
        for invalid in ["", "/claims", "two\nlines", "two\0lines"] { assert!(!b.queue(Some(a.clone()), invalid, now)); }
        assert!(!valid_command(&"😀".repeat(128)));
        assert!(valid_command(&"x".repeat(COMMAND_UNITS)));
        for _ in 0..COMMAND_LIMIT { assert!(b.queue(Some(a.clone()), "claims", now)); }
        assert!(!b.queue(Some(a.clone()), "overflow", now));
        let op = b.take(Some(&a), now).unwrap();
        assert_eq!(op.command, "claims");
        assert!(b.queue(Some(a.clone()), "queued during callback", now));
        assert!(b.take(Some(&a), now + MAX_AGE + Duration::from_millis(1)).is_none());
        assert!(b.commands.is_empty());
        b.observe(None);
        assert!(!b.queue(Some(a), "after unload", now));
    }

    #[test]
    fn snapshots_are_owned_and_expire_on_reconnect_or_pause() {
        fn owned<T: 'static + Send>() {}
        owned::<Snapshot>();
        let a = scope("first.example", 1, 1);
        let now = Instant::now();
        let mut b = Bridge::default();
        b.observe(Some(a.clone()));
        b.sample = Some((now, Snapshot { scope: a.clone(), position: [1.0, 2.0, 3.0], yaw: 4.0, pitch: 5.0,
            dimension: "minecraft:overworld".into(), tick: 20, partial_tick: 0.4, world_partial_tick: 0.3 }));
        assert_eq!(b.read(Some(&a), now).unwrap().tick, 20);
        assert!(b.read(Some(&a), now + MAX_AGE + Duration::from_millis(1)).is_none());
        assert!(b.read(Some(&scope("first.example", 1, 2)), now).is_none());
        b.observe(None);
        assert!(b.read(Some(&a), now).is_none());
    }
}
