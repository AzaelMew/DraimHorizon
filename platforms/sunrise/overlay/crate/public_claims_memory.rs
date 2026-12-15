//! Claim memory on the public Sunrise path: on Horizon SMP the shared land directory is loaded
//! for the account/server scope (the same `land-<hash>.json`), cached own claims are restored so
//! the minimap shows them at once, and an uncached connection asks the server for the background
//! `/claims` reply through `public_claims`. A server claim list updates that record; peers on the
//! current relay connection exchange `[DHC1]` pages through `relay_dispatch`.
//!
//! Disk reads and writes run on one bounded worker thread. Every job and result is tagged with
//! the exact owner (account, world epoch, server), path, scope and a fresh generation, and a
//! result from an earlier owner/path/generation is ignored. Writes are coalesced: at most one
//! save is in flight and the next save carries the latest directory after it finishes.
//!
//! The pinned API cannot observe typed commands, so typed `/claim`, `/unclaim` and `/claims`
//! neither update the directory immediately nor protect their replies here; a later refresh
//! updates the record. Single player has no remote session scope in this adapter.
use crate::{
    claim_directory as model, claim_replies, client_host::SessionHost, language::Language,
    map_history, public_chat, public_session::PublicSession, relay_dispatch, relay_types::Peer,
    runtime,
};
use mod_api::ClientHost;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TrySendError, sync_channel},
    },
    time::Instant,
};

/// How many jobs one bounded worker may queue; saves coalesce in the state before sending.
const JOB_QUEUE: usize = 4;
/// How many finished results wait for the next tick.
const RESULT_QUEUE: usize = 8;

/// The live account, world epoch and server; every memory state and job belongs to one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Owner {
    account: u128,
    epoch: u64,
    server: Option<String>,
}

fn owner(host: &dyn ClientHost) -> Option<Owner> {
    let player = host.local_player()?;
    Some(Owner {
        account: player.uuid(),
        epoch: player.entity().epoch().get(),
        server: host
            .client_session()
            .client_server()
            .and_then(|server| server.address)
            .map(|address| address.to_ascii_lowercase()),
    })
}

/// Identifies one exact in-memory instance of a scope's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tag {
    generation: u64,
    owner: Owner,
    path: PathBuf,
    scope: String,
}

enum Job {
    Load(Tag),
    Save(Tag, model::Directory),
}

struct DiskResult {
    tag: Tag,
    kind: DiskResultKind,
}

enum DiskResultKind {
    Load(Result<model::Directory, String>),
    Save(Result<(), String>),
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
static SENDER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();
static RESULTS: OnceLock<Mutex<Receiver<DiskResult>>> = OnceLock::new();

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Starts the single bounded disk worker on first use; `None` if it cannot be started.
fn worker() -> Option<&'static SyncSender<Job>> {
    SENDER
        .get_or_init(|| {
            let (jobs, inbox) = sync_channel::<Job>(JOB_QUEUE);
            let (done, results) = sync_channel::<DiskResult>(RESULT_QUEUE);
            let _ = RESULTS.set(Mutex::new(results));
            let completed = std::thread::Builder::new()
                .name("draimhorizon-claim-memory".into())
                .spawn(move || {
                    for job in inbox {
                        let (tag, kind) = match job {
                            Job::Load(tag) => {
                                let loaded = model::Directory::load(&tag.path, &tag.scope);
                                (tag, DiskResultKind::Load(loaded))
                            }
                            Job::Save(tag, directory) => {
                                let saved = directory.save(&tag.path, &tag.scope);
                                (tag, DiskResultKind::Save(saved))
                            }
                        };
                        if done.send(DiskResult { tag, kind }).is_err() {
                            break;
                        }
                    }
                })
                .ok();
            if completed.is_none() {
                return None;
            }
            Some(jobs)
        })
        .as_ref()
}

fn drain_results() -> Vec<DiskResult> {
    let Some(results) = RESULTS.get() else {
        return Vec::new();
    };
    let receiver = results.lock().unwrap_or_else(|e| e.into_inner());
    let mut drained = Vec::new();
    while let Ok(result) = receiver.try_recv() {
        drained.push(result);
    }
    drained
}

struct State {
    owner: Option<Owner>,
    generation: u64,
    scope: String,
    own: u128,
    name: String,
    path: PathBuf,
    directory: model::Directory,
    /// The load finished (with a directory or a corrupt-cache refusal); records may change.
    ready: bool,
    load_sent: bool,
    /// The one-time restore or background refresh for this scope has been decided.
    initialized: bool,
    writable: bool,
    saving: bool,
    dirty: bool,
    clock: Instant,
    sent: BTreeMap<String, (u64, usize)>,
    frames: Vec<String>,
    revision: u64,
    warning: Option<String>,
    cursor: usize,
    pull: bool,
    wanted: BTreeSet<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            owner: None,
            generation: 0,
            scope: String::new(),
            own: 0,
            name: String::new(),
            path: PathBuf::new(),
            directory: model::Directory::default(),
            ready: true,
            load_sent: false,
            initialized: true,
            writable: true,
            saving: false,
            dirty: false,
            clock: Instant::now(),
            sent: BTreeMap::new(),
            frames: Vec::new(),
            revision: 0,
            warning: None,
            cursor: 0,
            pull: false,
            wanted: BTreeSet::new(),
        }
    }
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut STATE
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}

fn language() -> Language {
    public_chat::state(|s| s.settings.language)
}

fn tag(s: &State) -> Option<Tag> {
    Some(Tag {
        generation: s.generation,
        owner: s.owner.clone()?,
        path: s.path.clone(),
        scope: s.scope.clone(),
    })
}

/// True only for the exact live instance: same owner, path, scope and generation. A result from
/// an old account, world epoch, server, instance path or replaced scope never matches.
fn is_current(s: &State, result: &Tag) -> bool {
    s.owner.as_ref() == Some(&result.owner)
        && s.generation == result.generation
        && s.path == result.path
        && s.scope == result.scope
}

fn mark_dirty(s: &mut State) {
    if s.writable {
        s.dirty = true;
    }
}

fn save_error(error: &str, language: Language) -> String {
    match language {
        Language::Russian => format!("[Клеймы] Кеш не сохранён: {error}"),
        Language::English => format!("[Claims] Cache not saved: {error}"),
    }
}

/// Applies a finished save to `s`, or ignores it when it belongs to another instance.
fn apply_save(s: &mut State, result: &DiskResult, language: Language) -> Option<String> {
    if !is_current(s, &result.tag) {
        return None;
    }
    let DiskResultKind::Save(outcome) = &result.kind else {
        return None;
    };
    s.saving = false;
    match outcome {
        Ok(()) => None,
        Err(error) => {
            let warning = save_error(error, language);
            s.warning = Some(warning.clone());
            Some(warning)
        }
    }
}

/// Accepts a finished load only for the live instance, applying a corrupt-cache refusal.
/// Returns own claims to restore and whether the initial refresh is due.
fn apply_load(
    s: &mut State,
    result: &DiskResult,
    language: Language,
) -> Option<(Option<Vec<runtime::Claim>>, bool)> {
    if !is_current(s, &result.tag) {
        return None;
    }
    let DiskResultKind::Load(outcome) = &result.kind else {
        return None;
    };
    s.ready = true;
    s.load_sent = false;
    match outcome {
        Ok(directory) => {
            s.directory = directory.clone();
            s.writable = true;
            if s.initialized {
                return None;
            }
            s.initialized = true;
            let land = s.directory.records.get(&s.own).map(|r| r.claims.clone());
            let refresh = land.is_none();
            Some((land, refresh))
        }
        Err(error) => {
            s.directory = model::Directory::default();
            s.writable = false;
            let message = match language {
                Language::Russian => format!("[Клеймы] Кеш повреждён: {error}"),
                Language::English => format!("[Claims] Cache is corrupted: {error}"),
            };
            s.warning = Some(message);
            if s.initialized {
                return None;
            }
            s.initialized = true;
            Some((None, true))
        }
    }
}

/// Whether a relay frame may touch this memory state: it must be for the live host owner and
/// the ready scope, from the exact single-session peer code listed on the server under that
/// name. Uninitialized or stale states accept nothing, even a `[DHC1] ?` request.
fn receive_gate(
    s: &State,
    current: Option<&Owner>,
    listed: bool,
    single: bool,
    live_code: bool,
) -> bool {
    s.ready && current.is_some() && s.owner.as_ref() == current && listed && single && live_code
}

/// Whether a server line may mutate the loaded directory for the live host owner.
fn observe_gate(s: &State, current: Option<&Owner>) -> bool {
    s.ready && current.is_some() && s.owner.as_ref() == current
}

/// Best-effort non-blocking flush of the latest dirty directory on leaving the scope. The
/// worker writes the old scope's own file; the late result is ignored as stale.
fn flush_dirty() {
    let pending = state(|s| {
        if s.dirty && s.writable && s.ready {
            Some((tag(s), s.directory.clone()))
        } else {
            None
        }
    });
    let Some((Some(tag), directory)) = pending else {
        return;
    };
    state(|s| s.dirty = false);
    if let Some(sender) = worker() {
        let _ = sender.try_send(Job::Save(tag, directory));
    }
}

pub fn reset() {
    flush_dirty();
    state(|s| *s = State::default());
}

pub fn network_reset() {
    state(|s| s.sent.clear());
}

/// Cached own claims from the directory, if this scope loaded them.
pub fn own() -> Option<Vec<runtime::Claim>> {
    state(|s| s.directory.records.get(&s.own).map(|r| r.claims.clone()))
}

/// Once a client tick: poll disk results, load a new scope on the worker, coalesce saves, then
/// restore/request own land and exchange the latest pages with the live relay peers.
pub fn tick(host: &mut dyn ClientHost) {
    if !host.on(runtime::ID) {
        reset();
        return;
    }
    // Host reads happen before any memory state lock.
    let remote = PublicSession(host).remote_session();
    let Some(remote) = remote else {
        reset();
        return;
    };
    let live_owner = owner(&*host);
    if !runtime::is_horizon_smp(&remote.address)
        || live_owner.as_ref().is_none_or(|current| {
            current.account != remote.uuid
                || current.server.as_deref() != Some(remote.address.to_ascii_lowercase().as_str())
        })
    {
        reset();
        return;
    }
    let current_owner = live_owner.unwrap_or(Owner {
        account: 0,
        epoch: 0,
        server: None,
    });
    let scope = remote.scope();
    let own = remote.uuid;
    let name = remote.name.clone();
    let language = language();
    let data_root = host.config_dir().to_path_buf();
    let mut notices: Vec<String> = Vec::new();

    // Finished disk work first: stale results never touch this instance.
    for result in drain_results() {
        let mut applied: Option<(Option<Vec<runtime::Claim>>, bool)> = None;
        state(|s| match result.kind {
            DiskResultKind::Load(_) => {
                applied = apply_load(s, &result, language);
            }
            DiskResultKind::Save(_) => {
                apply_save(s, &result, language);
            }
        });
        if let Some((land, refresh)) = applied {
            if let Some(land) = land {
                runtime::with_state(|s| s.restore(land));
            }
            if refresh && let Some(error) = crate::public_claims::refresh(&mut *host, Some(&scope))
            {
                notices.push(format!("[Claims] {error}"));
            }
        }
    }

    // Adopt a new account/server/world/instance path: fresh generation, nothing carried over.
    let hash = map_history::hash(scope.as_bytes());
    let path = data_root
        .join("claim_borders")
        .join(format!("land-{hash:016x}.json"));
    if state(|s| s.owner.as_ref() != Some(&current_owner) || s.scope != scope || s.path != path) {
        flush_dirty();
        state(|s| {
            *s = State {
                owner: Some(current_owner.clone()),
                generation: next_generation(),
                scope: scope.clone(),
                own,
                name,
                path,
                directory: model::Directory::default(),
                ready: false,
                load_sent: false,
                initialized: false,
                writable: true,
                saving: false,
                dirty: false,
                clock: Instant::now(),
                sent: BTreeMap::new(),
                frames: Vec::new(),
                revision: 0,
                warning: None,
                cursor: 0,
                pull: false,
                wanted: BTreeSet::new(),
            };
        });
        claim_replies::bind(&scope);
    }

    // Send the load once, and issue saves only from the latest snapshot with one in flight.
    let sender = worker();
    let ready = state(|s| {
        if !s.ready && !s.load_sent {
            if let Some(sender) = sender
                && let Some(tag) = tag(s)
                && sender.try_send(Job::Load(tag)).is_ok()
            {
                s.load_sent = true;
            }
        } else if s.ready
            && s.writable
            && s.dirty
            && !s.saving
            && let Some(sender) = sender
            && let Some(tag) = tag(s)
        {
            match sender.try_send(Job::Save(tag, s.directory.clone())) {
                Ok(()) => {
                    s.saving = true;
                    s.dirty = false;
                }
                Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => {
                    s.warning = Some(save_error("disk worker stopped", language));
                }
            }
        }
        s.ready
    });
    if !ready {
        for line in notices {
            let _ = host.chat_line(mod_api::Text::literal(&line));
        }
        return;
    }

    // The relay tick ran before this one: recompute the peers for this exact live owner.
    let live_owner = owner(&*host);
    if live_owner.as_ref() != Some(&current_owner) {
        reset();
        return;
    }
    let identity = relay_dispatch::own_identity();
    let peers = {
        let mut session = PublicSession(&mut *host);
        relay_dispatch::feature_peers(&mut session)
    };
    let (out, warning) = state(|s| {
        if s.owner.as_ref() != Some(&current_owner) || !s.ready {
            return (None, None);
        }
        if identity.len() == 24
            && let Some(record) = s.directory.records.get(&s.own).cloned()
            && (record.key != identity || record.name != s.name)
            && let Ok(true) = s.directory.local(s.own, &s.name, &identity, record.claims)
        {
            mark_dirty(s);
        }
        if let Some(record) = s.directory.records.get(&s.own)
            && record.revision != s.revision
        {
            match model::Directory::frames(record) {
                Ok(frames) => {
                    s.frames = frames;
                    s.revision = record.revision;
                }
                Err(e) => s.warning = Some(e),
            }
        }
        s.sent
            .retain(|code, _| peers.iter().any(|p| p.code == *code));
        if s.pull {
            s.wanted.extend(peers.iter().map(|p| p.code.clone()));
            s.pull = false;
        }
        s.wanted
            .retain(|code| peers.iter().any(|p| p.code == *code));
        if let Some(code) = s.wanted.iter().next().cloned() {
            return (Some((code, "[DHC1] ?".into(), 0, 0)), s.warning.take());
        }
        let mut out = None;
        if !s.frames.is_empty() && !peers.is_empty() {
            for n in 0..peers.len() {
                let i = (s.cursor + n) % peers.len();
                let p = &peers[i];
                let page = s
                    .sent
                    .get(&p.code)
                    .filter(|(r, _)| *r == s.revision)
                    .map_or(0, |(_, p)| *p);
                if page < s.frames.len() {
                    out = Some((p.code.clone(), s.frames[page].clone(), s.revision, page));
                    s.cursor = if page + 1 == s.frames.len() { i + 1 } else { i };
                    break;
                }
            }
        }
        (out, s.warning.take())
    });
    if let Some(warning) = warning {
        notices.push(warning);
    }
    if let Some((code, body, revision, page)) = out {
        // Recheck the live owner immediately before sending, with no lock held.
        let before_send = owner(&*host);
        if before_send.as_ref() == Some(&current_owner) {
            if relay_dispatch::feature_send(&code, &body) {
                state(|s| {
                    if s.owner.as_ref() != Some(&current_owner) || !s.ready {
                        return;
                    }
                    if revision == 0 {
                        s.wanted.remove(&code);
                    } else {
                        s.sent.insert(code, (revision, page + 1));
                    }
                });
            }
        } else {
            reset();
            return;
        }
    }
    for line in notices {
        let _ = host.chat_line(mod_api::Text::literal(&line));
    }
}

/// A server line before it is shown, once the chat state parsed it: a complete claim list
/// updates this live owner's own record, so the peers get the new pages.
pub fn observe(host: &dyn ClientHost, system: bool, line: &str) {
    if !system || line.len() > 262144 {
        return;
    }
    let current = owner(host);
    let text = runtime::strip_formatting(line);
    let text = text.trim();
    let complete = runtime::with_state(|s| s.shared_claims());
    let language = language();
    state(|s| {
        if !observe_gate(s, current.as_ref()) {
            return;
        }
        if text.starts_with("Your chunks (")
            && let Some(land) = complete
        {
            let own = s.own;
            let key = s
                .directory
                .records
                .get(&own)
                .map_or(String::new(), |r| r.key.clone());
            let name = s.name.clone();
            match s.directory.local(own, &name, &key, land) {
                Ok(true) => mark_dirty(s),
                Err(e) => {
                    let text = format!(
                        "{} {}",
                        language.text("[Клеймы]", "[Claims]"),
                        model::Directory::error_text(&e, language)
                    );
                    s.warning = Some(text);
                }
                _ => {}
            }
        }
    });
}

/// A `[DHC1]` relay frame: pages of a peer's claim list, accepted only for the live host owner,
/// a loaded scope, and the exact single-session peer code listed on this server by that name.
pub fn receive(
    host: &dyn ClientHost,
    peer: &Peer,
    body: &str,
    tab: &[(u128, String)],
    single: bool,
) {
    let current = owner(host);
    let listed = tab
        .iter()
        .any(|(id, name)| *id == peer.uuid && name.eq_ignore_ascii_case(&peer.name));
    let live_code = relay_dispatch::is_single_peer(&peer.code, peer.uuid, &peer.name);
    let language = language();
    state(|s| {
        if !receive_gate(s, current.as_ref(), listed, single, live_code) {
            return;
        }
        if body == "[DHC1] ?" {
            s.sent.remove(&peer.code);
            return;
        }
        if peer.uuid == s.own {
            return;
        }
        let time = now(s);
        match s
            .directory
            .receive(peer.uuid, &peer.name, &peer.code, body, time)
        {
            Ok(true) => mark_dirty(s),
            Err(e) => {
                s.warning = Some(format!(
                    "{} {}",
                    language.text("[Клеймы]", "[Claims]"),
                    model::Directory::error_text(&e, language)
                ));
            }
            _ => {}
        }
    });
}

fn now(s: &State) -> u64 {
    s.clock.elapsed().as_millis() as u64
}

/// Forgets every other owner and asks the peers for their pages again.
pub fn clear_others() {
    state(|s| {
        let own = s.own;
        s.directory.forget_others(own);
        s.pull = true;
        mark_dirty(s);
    });
}

/// True when the directory already holds a record for `uuid`.
pub fn known(uuid: u128) -> bool {
    state(|s| s.directory.records.contains_key(&uuid))
}

/// Other owners' land from the directory: `(name, claims)`.
pub fn others() -> Vec<(String, Vec<runtime::Claim>)> {
    state(|s| {
        s.directory
            .records
            .iter()
            .filter(|(id, _)| **id != s.own)
            .map(|(_, r)| (r.name.clone(), r.claims.clone()))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(account: u128, epoch: u64, server: &str) -> Owner {
        Owner {
            account,
            epoch,
            server: Some(server.into()),
        }
    }

    fn ready_state() -> State {
        State {
            owner: Some(owner(42, 2, "play.example")),
            generation: 5,
            scope: "play.example#0000000000000000000000000000002a".into(),
            own: 42,
            name: "Me".into(),
            path: PathBuf::from("land-test.json"),
            directory: model::Directory::default(),
            ready: true,
            initialized: true,
            writable: true,
            ..State::default()
        }
    }

    #[test]
    fn a_changed_scope_replaces_the_previous_directory_and_pages() {
        reset();
        state(|s| {
            s.scope = "play.example:25565#0000000000000000000000000000002a".into();
            s.own = 42;
            s.sent.insert("peer".into(), (7, 1));
            s.wanted.insert("peer".into());
            s.revision = 7;
        });
        reset();
        state(|s| {
            assert!(s.scope.is_empty());
            assert!(s.sent.is_empty());
            assert!(s.wanted.is_empty());
            assert_eq!(s.revision, 0);
            assert!(s.directory.records.is_empty());
        });
    }

    #[test]
    fn stale_worker_results_are_ignored_across_owner_path_scope_and_generation() {
        let live = ready_state();
        let current = tag(&live).unwrap();
        assert!(is_current(&live, &current));
        for stale in [
            Tag {
                generation: current.generation - 1,
                ..current.clone()
            },
            Tag {
                owner: owner(43, 2, "play.example"),
                ..current.clone()
            },
            Tag {
                owner: owner(42, 3, "play.example"),
                ..current.clone()
            },
            Tag {
                owner: owner(42, 2, "other.example"),
                ..current.clone()
            },
            Tag {
                path: PathBuf::from("land-other.json"),
                ..current.clone()
            },
            Tag {
                scope: "play.example#0000000000000000000000000000002b".into(),
                ..current.clone()
            },
        ] {
            assert!(!is_current(&live, &stale), "{stale:?}");
        }
    }

    #[test]
    fn a_failed_save_is_reported_and_a_stale_result_never_finishes_the_live_save() {
        let mut live = ready_state();
        live.saving = true;
        let current = tag(&live).unwrap();
        let stale = DiskResult {
            tag: Tag {
                generation: current.generation - 1,
                ..current.clone()
            },
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        assert_eq!(apply_save(&mut live, &stale, Language::English), None);
        assert!(live.saving, "a stale result must not finish the live save");
        assert!(live.warning.is_none());
        let failed = DiskResult {
            tag: current.clone(),
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        let warning = apply_save(&mut live, &failed, Language::English).unwrap();
        assert!(warning.contains("disk full"));
        assert!(!live.saving, "the live save finished, failed");
        assert!(live.warning.is_some());
        let ok = DiskResult {
            tag: current,
            kind: DiskResultKind::Save(Ok(())),
        };
        live.saving = true;
        assert_eq!(apply_save(&mut live, &ok, Language::English), None);
        assert!(!live.saving);
    }

    #[test]
    fn loads_are_accepted_only_for_the_live_generation_and_corrupt_files_refuse_writes() {
        let mut live = State {
            owner: Some(owner(42, 2, "play.example")),
            generation: 9,
            scope: "s#42".into(),
            own: 42,
            name: "Me".into(),
            path: PathBuf::from("land.json"),
            ready: false,
            load_sent: true,
            initialized: false,
            writable: true,
            ..State::default()
        };
        let current = tag(&live).unwrap();
        let stale = DiskResult {
            tag: Tag {
                generation: 8,
                ..current.clone()
            },
            kind: DiskResultKind::Load(Err("corrupt".into())),
        };
        assert_eq!(apply_load(&mut live, &stale, Language::English), None);
        assert!(!live.ready, "stale load must not initialize this instance");
        let corrupt = DiskResult {
            tag: current,
            kind: DiskResultKind::Load(Err("corrupt".into())),
        };
        let (land, refresh) = apply_load(&mut live, &corrupt, Language::English).unwrap();
        assert!(land.is_none() && refresh);
        assert!(live.ready && !live.writable);
        assert!(live.warning.is_some());
        mark_dirty(&mut live);
        assert!(!live.dirty, "a refused corrupt cache is never written");
    }

    #[test]
    fn receive_requires_live_owner_ready_scope_single_session_and_current_peer_code() {
        let live = ready_state();
        let current = owner(42, 2, "play.example");
        assert!(receive_gate(&live, Some(&current), true, true, true));
        // Duplicate session: `single` false is refused even with a listed name and live code.
        assert!(!receive_gate(&live, Some(&current), true, false, true));
        // Stale owner (different account, world epoch or server).
        assert!(!receive_gate(
            &live,
            Some(&owner(43, 2, "play.example")),
            true,
            true,
            true
        ));
        assert!(!receive_gate(
            &live,
            Some(&owner(42, 3, "play.example")),
            true,
            true,
            true
        ));
        // Stale code no longer held by the single live session.
        assert!(!receive_gate(&live, Some(&current), true, true, false));
        // Unlisted name.
        assert!(!receive_gate(&live, Some(&current), false, true, true));
        // Uninitialized state refuses everything, including a `[DHC1] ?` request.
        let unready = State {
            ready: false,
            ..ready_state()
        };
        assert!(!receive_gate(&unready, Some(&current), true, true, true));
        let unowned = State {
            owner: None,
            ..ready_state()
        };
        assert!(!receive_gate(&unowned, Some(&current), true, true, true));
        // Server lines mutate only a loaded state for the live owner.
        assert!(observe_gate(&live, Some(&current)));
        assert!(!observe_gate(&live, Some(&owner(42, 3, "play.example"))));
        assert!(!observe_gate(&live, None));
        assert!(!observe_gate(&unready, Some(&current)));
    }
}
