// Shared process-local state. Both native adapters use this one owner; persisted formats stay unchanged.
use crate::{claims, party, relay_settings, visualization, waypoints};
use claim_borders_relay_client::relay_types as websocket;
use claim_borders_relay_client::translation::Language;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Language-neutral connection status; render it using the current UI language.
#[derive(Clone)]
pub enum NetStatus {
    Off,
    Connecting,
    Connected,
    Lost(String),
    Text(String),
}
impl NetStatus {
    pub fn text(&self, language: Language) -> String {
        match self {
            Self::Off => language.text("Relay отключён", "Relay disconnected").into(),
            Self::Connecting => language
                .text(
                    "Подключение к WebSocket relay…",
                    "Connecting to WebSocket relay…",
                )
                .into(),
            Self::Connected => language
                .text("WebSocket подключён · E2E", "WebSocket connected · E2E")
                .into(),
            Self::Lost(reason) => format!(
                "{}: {reason}",
                language.text("Нет связи с relay", "No relay connection")
            ),
            Self::Text(text) => text.clone(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Relay {
    Off,
    WebSocket,
}

pub struct Client {
    /// The game tick the map's source was last rebuilt at (see `frame`).
    pub map_tick: u64,
    pub reconnect_initialized: bool,
    pub scope: String,
    pub own: u128,
    pub root: PathBuf,
    pub waypoints: Option<waypoints::WaypointStore>,
    pub party: Option<party::Party>,
    pub relay: Relay,
    pub started: Instant,
    pub last_send: u64,
    pub last_status: BTreeMap<u128, u64>,
    pub last_snapshots: BTreeMap<u128, party::Snapshot>,
    pub status_cursor: usize,
    pub last_hello: BTreeMap<u128, u64>,
    pub last_claims: BTreeMap<u128, u64>,
    pub claim_revision: u64,
    pub own_claims: Option<Vec<claims::Claim>>,
    pub controls: VecDeque<party::Outbound>,
    pub pages: VecDeque<party::Outbound>,
    pub network: Option<Box<dyn websocket::Transport>>,
    pub pins: Option<relay_settings::PinStore>,
    pub connected: bool,
    pub own_code: String,
    pub auto_relay: bool,
    pub manual_off: bool,
    pub last_auto: u64,
    pub avatars: BTreeMap<u128, String>,
    pub network_status: NetStatus,
    pub peers: Vec<websocket::Peer>,
    pub pending_codes: BTreeMap<u128, String>,
    pub cached_territories: Vec<claims::Claim>,
    pub cached_at: u64,
    pub tab_cache: Vec<(u128, String)>,
    pub tab_at: u64,
    pub share_warning: bool,
    pub visual: visualization::Settings,
    pub visual_writable: bool,
    pub menu_feedback: String,
}

impl Default for Client {
    fn default() -> Self {
        Self {
            map_tick: u64::MAX,
            reconnect_initialized: false,
            scope: String::new(),
            own: 0,
            root: PathBuf::new(),
            waypoints: None,
            party: None,
            relay: Relay::Off,
            started: Instant::now(),
            last_send: 0,
            last_status: BTreeMap::new(),
            last_snapshots: BTreeMap::new(),
            status_cursor: 0,
            last_hello: BTreeMap::new(),
            last_claims: BTreeMap::new(),
            claim_revision: 1,
            own_claims: None,
            controls: VecDeque::new(),
            pages: VecDeque::new(),
            network: None,
            pins: None,
            connected: false,
            own_code: String::new(),
            auto_relay: true,
            manual_off: false,
            last_auto: 0,
            avatars: BTreeMap::new(),
            network_status: NetStatus::Off,
            peers: Vec::new(),
            pending_codes: BTreeMap::new(),
            cached_territories: Vec::new(),
            cached_at: 0,
            tab_cache: Vec::new(),
            tab_at: 0,
            share_warning: false,
            visual: visualization::Settings::default(),
            visual_writable: true,
            menu_feedback: String::new(),
        }
    }
}

/// Tests that touch the process-wide state hold this, so they never interleave.
#[cfg(test)]
pub static TEST_LOCK: Mutex<()> = Mutex::new(());

pub fn state<T>(f: impl FnOnce(&mut Client) -> T) -> T {
    static CLIENT: OnceLock<Mutex<Client>> = OnceLock::new();
    let mut client = CLIENT
        .get_or_init(|| Mutex::new(Client::default()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    f(&mut client)
}

fn load(
    scope: String,
    own: u128,
    root: PathBuf,
    auto_relay: bool,
    remote: bool,
    seed: u64,
) -> (Client, Vec<String>) {
    let mut client = Client {
        scope,
        own,
        root,
        auto_relay,
        ..Client::default()
    };
    let mut errors = Vec::new();
    match waypoints::WaypointStore::load(&client.root.join("waypoints.json")) {
        Ok(store) => client.waypoints = Some(store),
        Err(error) => errors.push(format!("Waypoint storage disabled: {error}")),
    }
    match visualization::Settings::load(&client.root.join("visualization.json")) {
        Ok(settings) => client.visual = settings,
        Err(error) => {
            client.visual_writable = false;
            errors.push(format!(
                "Visualization uses defaults; saved file needs repair: {error}"
            ));
        }
    }
    match relay_settings::PinStore::load(&client.root.join("relay-contacts.json")) {
        Ok(pins) => client.pins = Some(pins),
        Err(error) => errors.push(format!("Relay contacts disabled: {error}")),
    }
    if remote {
        match party::Party::load(&party_path(&client), &client.scope, seed) {
            Ok(p) => client.party = Some(p),
            Err(error) => errors.push(format!("Party storage disabled: {error}")),
        }
    }
    (client, errors)
}

/// Initialize the existing storage layout once per scope; failed stores stay disabled.
pub fn initialize(
    scope: String,
    own: u128,
    root: PathBuf,
    auto_relay: bool,
    remote: bool,
) -> Vec<String> {
    if state(|c| c.scope == scope) {
        return Vec::new();
    }
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let (client, errors) = load(scope, own, root, auto_relay, remote, seed);
    state(|c| *c = client);
    errors
}

pub fn party_path(client: &Client) -> PathBuf {
    // File name has no server-controlled path components; the file also verifies scope.
    let hash = client.scope.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    client
        .root
        .join(format!("party-websocket-{hash:016x}.json"))
}

/// Drop transport handles and all transient queues before another account/realm can run.
/// Dropping this state does not write or delete identities, friendships or consent files.
pub fn reset() {
    state(|client| *client = Client::default());
}

/// Both callback paths must invalidate the same owner before handling the next session.
pub fn observe(
    boundary: &mut crate::client_host::SessionBoundary,
    current: Option<&crate::client_host::RemoteSession>,
) -> bool {
    if !boundary.observe(current) {
        return false;
    }
    reset();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_host::{RemoteSession, SessionBoundary};

    #[test]
    fn callbacks_preserve_work_in_one_session_and_drop_it_on_account_or_realm_changes() {
        let _serial = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut boundary = SessionBoundary::default();
        let mut session = RemoteSession {
            address: "play.example".into(),
            uuid: 1,
            name: "Player".into(),
        };
        assert!(observe(&mut boundary, Some(&session)));
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        struct TestTransport(std::sync::Arc<std::sync::atomic::AtomicBool>);
        impl websocket::Transport for TestTransport {
            fn try_event(&self) -> Option<websocket::Event> {
                None
            }
            fn send(&self, _: &str, _: &str) -> Result<(), String> {
                Ok(())
            }
        }
        impl Drop for TestTransport {
            fn drop(&mut self) {
                self.0.store(true, std::sync::atomic::Ordering::Release);
            }
        }
        state(|c| {
            c.network = Some(Box::new(TestTransport(cancelled.clone())));
            c.scope = session.scope();
            c.connected = true;
            c.pending_codes.insert(2, "unaccepted-key".into());
            c.tab_cache.push((2, "Other".into()));
            c.last_status.insert(2, 50);
        });
        assert!(!observe(&mut boundary, Some(&session)));
        state(|c| assert!(c.connected && c.pending_codes.contains_key(&2)));
        assert!(!cancelled.load(std::sync::atomic::Ordering::Acquire));
        session.uuid = 3;
        assert!(observe(&mut boundary, Some(&session)));
        assert!(cancelled.load(std::sync::atomic::Ordering::Acquire));
        state(|c| {
            assert!(!c.connected && c.scope.is_empty());
            assert!(c.pending_codes.is_empty() && c.tab_cache.is_empty());
            assert!(c.last_status.is_empty() && c.network.is_none());
        });
        state(|c| c.pending_codes.insert(2, "pending-in-next-account".into()));
        session.address = "other.example".into();
        assert!(observe(&mut boundary, Some(&session)));
        state(|c| assert!(c.pending_codes.is_empty()));
        state(|c| c.connected = true);
        assert!(observe(&mut boundary, None));
        state(|c| assert!(!c.connected));
    }

    #[test]
    fn public_initialization_keeps_friendships_pins_private_settings_and_corrupt_files() {
        let root = std::env::temp_dir().join(format!(
            "draimhorizon-session-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let scope = RemoteSession {
            address: "play.example".into(),
            uuid: 1,
            name: "Alice".into(),
        }
        .scope();
        let (original, errors) = load(scope.clone(), 1, root.clone(), false, true, 1);
        assert!(errors.is_empty());
        let path = party_path(&original);
        let mut alice = party::Party::new(&scope, 1);
        let mut bob = party::Party::new("other-account", 2);
        let invitation = alice.invite(2, "Bob", 0).unwrap().remove(0);
        bob.receive(1, "Alice", &invitation.body, 1).unwrap();
        let accepted = bob.accept(1, 2).unwrap().remove(0);
        alice.receive(2, "Bob", &accepted.body, 3).unwrap();
        alice.save(&path).unwrap();
        let contacts = root.join("relay-contacts.json");
        let code = "0123456789abcdef01234567";
        let mut pins = relay_settings::PinStore::default();
        pins.pin(&scope, 2, code).unwrap();
        pins.save(&contacts).unwrap();
        let private = root.join("relay.json");
        std::fs::write(&private, b"retained-private-configuration").unwrap();
        let saved = std::fs::read(&path).unwrap();
        let (loaded, errors) = load(scope.clone(), 1, root.clone(), false, true, 3);
        assert!(errors.is_empty());
        assert!(!loaded.auto_relay && loaded.network.is_none());
        assert_eq!(loaded.party.as_ref().unwrap().friends(), alice.friends());
        assert_eq!(loaded.pins.as_ref().unwrap().get(&scope, 2), Some(code));
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        std::fs::write(&contacts, b"invalid-contacts").unwrap();
        let (failed, errors) = load(scope, 1, root.clone(), false, true, 4);
        assert!(failed.pins.is_none());
        assert!(
            errors
                .iter()
                .any(|e| e.starts_with("Relay contacts disabled:"))
        );
        assert_eq!(std::fs::read(&contacts).unwrap(), b"invalid-contacts");
        assert_eq!(
            std::fs::read(&private).unwrap(),
            b"retained-private-configuration"
        );
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        for file in [path, contacts, private] {
            std::fs::remove_file(file).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}
