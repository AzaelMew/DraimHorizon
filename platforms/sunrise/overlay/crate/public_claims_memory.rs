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
//! A typed `/claim` or `/unclaim` remembers the player's chunk for 15 seconds, and the server's
//! confirmation for that chunk updates the record. Single player has no remote session scope in
//! this adapter.
use crate::{
    claim_directory as model, claim_replies, client_host::SessionHost, language::Language,
    map_history, public_chat, public_session::PublicSession, relay_dispatch, relay_types::Peer,
    runtime,
};
use mod_api::ClientHost;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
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
    if crate::TEST_PREVIEW || !host.on(runtime::ID) { return None; }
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
    Save(Tag, u64, model::Directory),
}

struct DiskResult {
    tag: Tag,
    /// Unique id of the save attempt this result belongs to; 0 for loads.
    write: u64,
    kind: DiskResultKind,
}

enum DiskResultKind {
    Load(Result<model::Directory, String>),
    Save(Result<(), String>),
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
static NEXT_WRITE: AtomicU64 = AtomicU64::new(1);
static SENDER: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();
static RESULTS: OnceLock<Mutex<Receiver<DiskResult>>> = OnceLock::new();

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// A fresh id for one save attempt; results acknowledge only the exact attempt they belong to.
fn next_write() -> u64 {
    NEXT_WRITE.fetch_add(1, Ordering::Relaxed)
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
                        let (tag, write, kind) = match job {
                            Job::Load(tag) => {
                                let loaded = model::Directory::load(&tag.path, &tag.scope);
                                (tag, 0, DiskResultKind::Load(loaded))
                            }
                            Job::Save(tag, write, directory) => {
                                let saved = directory.save(&tag.path, &tag.scope);
                                (tag, write, DiskResultKind::Save(saved))
                            }
                        };
                        if done.send(DiskResult { tag, write, kind }).is_err() {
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
    /// Latest unconfirmed snapshot; kept for retry or scope exit until a save succeeds.
    pending_save: Option<model::Directory>,
    saving: bool,
    /// Write id of the live save attempt currently in flight; 0 when none.
    saving_write: u64,
    dirty: bool,
    backoff_ms: u64,
    retry_at_ms: u64,
    clock: Instant,
    sent: BTreeMap<String, (u64, usize)>,
    frames: Vec<String>,
    revision: u64,
    warning: Option<String>,
    cursor: usize,
    pull: bool,
    wanted: BTreeSet<String>,
    claims_typed: VecDeque<(bool, String, i32, i32, u64)>,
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
            pending_save: None,
            saving: false,
            saving_write: 0,
            dirty: false,
            backoff_ms: 0,
            retry_at_ms: 0,
            clock: Instant::now(),
            sent: BTreeMap::new(),
            frames: Vec::new(),
            revision: 0,
            warning: None,
            cursor: 0,
            pull: false,
            wanted: BTreeSet::new(),
            claims_typed: VecDeque::new(),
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

const SAVE_RETRY_MIN_MS: u64 = 1000;
const SAVE_RETRY_MAX_MS: u64 = 30_000;
/// Bounded snapshots kept for scopes that have already been left.
const EXIT_QUEUE: usize = 4;
const EXIT_RETRY_MIN_MS: u64 = 1000;
const EXIT_RETRY_MAX_MS: u64 = 30_000;

fn schedule_retry(s: &mut State) -> u64 {
    s.backoff_ms = if s.backoff_ms == 0 {
        SAVE_RETRY_MIN_MS
    } else {
        (s.backoff_ms * 2).min(SAVE_RETRY_MAX_MS)
    };
    s.retry_at_ms = now(s).saturating_add(s.backoff_ms);
    s.backoff_ms
}

/// Applies a finished save to `s`, or ignores it when it belongs to another instance. A failed
/// save keeps the latest snapshot pending and schedules a backed-off retry with a warning.
fn apply_save(s: &mut State, result: &DiskResult, language: Language) -> Option<String> {
    if !is_current(s, &result.tag) {
        return None;
    }
    let DiskResultKind::Save(outcome) = &result.kind else {
        return None;
    };
    // Only the exact in-flight attempt may finish this save; an older attempt's Ok or Err is
    // not this snapshot's confirmation.
    if result.write == 0 || result.write != s.saving_write {
        return None;
    }
    s.saving = false;
    s.saving_write = 0;
    match outcome {
        Ok(()) => {
            s.backoff_ms = 0;
            s.retry_at_ms = 0;
            if s.dirty {
                s.pending_save = Some(s.directory.clone());
                s.dirty = false;
            } else {
                s.pending_save = None;
            }
            None
        }
        Err(error) => {
            s.pending_save = Some(s.directory.clone());
            s.dirty = false;
            schedule_retry(s);
            let warning = save_error(error, language);
            s.warning = Some(warning.clone());
            Some(warning)
        }
    }
}

/// Queues one bounded save attempt: keeps `pending_save` until the worker accepts it, and on a
/// full or stopped worker keeps it for a backed-off retry with an explicit warning.
fn dispatch_save(s: &mut State, sender: Option<&SyncSender<Job>>, language: Language) {
    if !s.ready || !s.writable {
        return;
    }
    if s.dirty && !s.saving {
        s.pending_save = Some(s.directory.clone());
        s.dirty = false;
    }
    if s.saving || s.pending_save.is_none() || now(s) < s.retry_at_ms {
        return;
    }
    let Some(snapshot) = s.pending_save.clone() else {
        return;
    };
    let Some(tag) = tag(s) else {
        return;
    };
    let Some(sender) = sender else {
        s.warning = Some(save_error("disk worker is unavailable", language));
        schedule_retry(s);
        return;
    };
    let write = next_write();
    match sender.try_send(Job::Save(tag, write, snapshot)) {
        Ok(()) => {
            s.saving = true;
            s.saving_write = write;
        }
        Err(TrySendError::Full(_)) => {
            s.warning = Some(match language {
                Language::Russian => "[Клеймы] Сохранение кеша отложено: очередь занята".into(),
                Language::English => "[Claims] Cache save delayed: worker queue is full".into(),
            });
            schedule_retry(s);
        }
        Err(TrySendError::Disconnected(_)) => {
            s.warning = Some(save_error("disk worker stopped", language));
            schedule_retry(s);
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

#[derive(Debug, PartialEq, Eq)]
enum ExitOutcome {
    Unknown,
    Done,
    Failed { error: String, retry_ms: u64 },
}

struct ExitRecord {
    tag: Tag,
    directory: model::Directory,
    in_flight: bool,
    /// Write id of the exit save attempt currently in flight; 0 when none.
    write: u64,
    backoff_ms: u64,
    retry_at: Option<Instant>,
}

/// Exited scopes whose latest snapshot is not yet confirmed written. One bounded queue keeps
/// coalesced snapshots by exact path/scope; when full, the oldest distinct entry is evicted with
/// an explicit diagnostic (capacity loss is reported, not hidden).
#[derive(Default)]
struct ExitQueue {
    records: VecDeque<ExitRecord>,
}

impl ExitQueue {
    #[cfg(test)]
    fn len(&self) -> usize {
        self.records.len()
    }

    fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// True while this file path has an exiting snapshot awaiting a confirmed write; a new Load
    /// for the path must wait behind it instead of restoring an older cache.
    fn blocks_path(&self, path: &std::path::Path) -> bool {
        self.records.iter().any(|r| r.tag.path == path)
    }

    /// Coalesces an existing snapshot for the exact path/scope (newest wins) or pushes a new
    /// record. Returns the evicted tag when a distinct entry had to leave the bounded queue.
    fn push(&mut self, tag: Tag, directory: model::Directory) -> Option<Tag> {
        self.records
            .retain(|r| !(r.tag.path == tag.path && r.tag.scope == tag.scope));
        let evicted = if self.records.len() >= EXIT_QUEUE {
            self.records.pop_front().map(|r| r.tag)
        } else {
            None
        };
        self.records.push_back(ExitRecord {
            tag,
            directory,
            in_flight: false,
            write: 0,
            backoff_ms: 0,
            retry_at: None,
        });
        evicted
    }

    /// Hands due deferred or retry snapshots to the worker in queue order; never blocks.
    fn dispatch(&mut self, sender: Option<&SyncSender<Job>>, now: Instant) -> usize {
        let Some(sender) = sender else {
            return 0;
        };
        let mut sent = 0;
        for record in self.records.iter_mut() {
            if record.in_flight || record.retry_at.is_some_and(|at| now < at) {
                continue;
            }
            let write = next_write();
            match sender.try_send(Job::Save(
                record.tag.clone(),
                write,
                record.directory.clone(),
            )) {
                Ok(()) => {
                    record.in_flight = true;
                    record.write = write;
                    sent += 1;
                }
                Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => break,
            }
        }
        sent
    }

    /// Routes a completed worker Save result for an exiting snapshot: success releases the
    /// record, a disk failure keeps it with bounded backoff and an explicit retry outcome.
    fn absorb(&mut self, result: &DiskResult, now: Instant) -> ExitOutcome {
        let DiskResultKind::Save(outcome) = &result.kind else {
            return ExitOutcome::Unknown;
        };
        // A result confirms only the exact exiting snapshot attempt it belongs to: a same-tag
        // older write (or a coalesced replacement's older attempt) never releases the record.
        let Some(i) = self
            .records
            .iter()
            .position(|r| r.tag == result.tag && r.write != 0 && r.write == result.write)
        else {
            return ExitOutcome::Unknown;
        };
        match outcome {
            Ok(()) => {
                self.records.remove(i);
                ExitOutcome::Done
            }
            Err(error) => {
                let record = &mut self.records[i];
                record.in_flight = false;
                record.write = 0;
                record.backoff_ms = if record.backoff_ms == 0 {
                    EXIT_RETRY_MIN_MS
                } else {
                    (record.backoff_ms * 2).min(EXIT_RETRY_MAX_MS)
                };
                record.retry_at = Some(now + std::time::Duration::from_millis(record.backoff_ms));
                ExitOutcome::Failed {
                    error: error.clone(),
                    retry_ms: record.backoff_ms,
                }
            }
        }
    }
}

fn exit_queue() -> &'static Mutex<ExitQueue> {
    static EXITING: OnceLock<Mutex<ExitQueue>> = OnceLock::new();
    EXITING.get_or_init(|| Mutex::new(ExitQueue::default()))
}

fn exit_blocks_path(path: &std::path::Path) -> bool {
    exit_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .blocks_path(path)
}

fn flush_exiting() {
    if exit_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_empty()
    {
        return;
    }
    let Some(sender) = worker() else {
        return;
    };
    let mut queue = exit_queue().lock().unwrap_or_else(|e| e.into_inner());
    queue.dispatch(Some(sender), Instant::now());
}

/// Hands a leaving scope's latest snapshot to the exit queue, coalesced by exact path/scope.
/// It stays tracked until the worker confirms the write, retrying failed writes with bounded
/// backoff; only a full queue of distinct scopes evicts the oldest with a diagnostic.
fn queue_exit(s: &State, sender: Option<&SyncSender<Job>>) {
    if !s.ready || !s.writable || !(s.dirty || s.pending_save.is_some()) {
        return;
    }
    let Some(tag) = tag(s) else {
        return;
    };
    let snapshot = s.directory.clone();
    let mut queue = exit_queue().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(evicted) = queue.push(tag, snapshot) {
        eprintln!(
            "[DraimHorizon] claim memory: dropped unsaved cache for {} (exit save queue full)",
            evicted.scope
        );
    }
    queue.dispatch(sender, Instant::now());
}

/// Adopts the live instance before any disk result is applied: a different owner, scope or
/// instance path starts a fresh generation and hands the old scope's latest snapshot off for
/// writing. Returns true when a new instance was adopted.
fn adopt_live(
    s: &mut State,
    current_owner: &Owner,
    scope: &str,
    own: u128,
    name: String,
    path: PathBuf,
    sender: Option<&SyncSender<Job>>,
) -> bool {
    if s.owner.as_ref() == Some(current_owner) && s.scope == scope && s.path == path {
        return false;
    }
    leaving_snapshot(s, sender);
    *s = State {
        owner: Some(current_owner.clone()),
        generation: next_generation(),
        scope: scope.to_owned(),
        own,
        name,
        path,
        ready: false,
        load_sent: false,
        initialized: false,
        clock: Instant::now(),
        ..State::default()
    };
    true
}

fn leaving_snapshot(s: &State, sender: Option<&SyncSender<Job>>) {
    queue_exit(s, sender);
}

pub fn reset() {
    let needs = state(|s| s.ready && s.writable && (s.dirty || s.pending_save.is_some()));
    let sender = if needs { worker() } else { None };
    state(|s| {
        leaving_snapshot(s, sender);
        *s = State::default();
    });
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
    if crate::TEST_PREVIEW { return; }
    // Retry exiting snapshots whose worker handoff or disk write is still owed.
    flush_exiting();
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
    let sender = worker();

    // Adopt the live instance BEFORE any completed disk result is applied: an old scope's load
    // must never restore its land into a new account, world or instance path.
    let hash = map_history::hash(scope.as_bytes());
    let path = data_root
        .join("claim_borders")
        .join(format!("land-{hash:016x}.json"));
    if state(|s| {
        adopt_live(
            s,
            &current_owner,
            &scope,
            own,
            name.clone(),
            path.clone(),
            sender,
        )
    }) {
        claim_replies::bind(&scope);
    }

    // Finished disk work for the live instance only: stale results from the previous scope are
    // ignored after the adoption above.
    for result in drain_results() {
        // Exiting snapshots keep their own records until the worker confirms the write.
        let exited = exit_queue()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .absorb(&result, Instant::now());
        match exited {
            ExitOutcome::Unknown => {}
            ExitOutcome::Done => continue,
            ExitOutcome::Failed { error, retry_ms } => {
                eprintln!(
                    "[DraimHorizon] claim memory: exit cache save failed ({error}); retrying in {retry_ms} ms"
                );
                continue;
            }
        }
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
            // Recheck the live host owner immediately before restoring or refreshing.
            if owner(&*host).as_ref() != Some(&current_owner) {
                reset();
                return;
            }
            if let Some(land) = land {
                runtime::with_state(|s| s.restore(land));
            }
            if refresh && let Some(error) = crate::public_claims::refresh(&mut *host, Some(&scope))
            {
                notices.push(format!("[Claims] {error}"));
            }
        }
    }

    // Never enqueue a Load for a path ahead of an exiting snapshot still awaiting a confirmed
    // write: the loaded cache must include that snapshot, not predate it.
    let exit_blocked = exit_blocks_path(&path);
    let ready = state(|s| {
        if !exit_blocked
            && !s.ready
            && !s.load_sent
            && let Some(sender) = sender
            && let Some(tag) = tag(s)
            && sender.try_send(Job::Load(tag)).is_ok()
        {
            s.load_sent = true;
        }
        s.ready
    });
    if !ready {
        for line in notices {
            let _ = host.chat_line(mod_api::Text::literal(&line));
        }
        return;
    }
    state(|s| dispatch_save(s, sender, language));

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
            return;
        }
        let Some((add, x, z)) = model::confirmation(text) else {
            return;
        };
        let now = s.clock.elapsed().as_millis() as u64;
        match confirm(s, add, x, z, now) {
            Ok(Some(land)) => runtime::with_state(|r| r.restore(land)),
            Err(e) => {
                s.warning = Some(format!(
                    "{} {}",
                    language.text("[Клеймы]", "[Claims]"),
                    model::Directory::error_text(&e, language)
                ));
            }
            Ok(None) => {}
        }
    });
}

fn confirm(
    s: &mut State,
    add: bool,
    x: i32,
    z: i32,
    now: u64,
) -> Result<Option<Vec<runtime::Claim>>, String> {
    s.claims_typed
        .retain(|p| now.saturating_sub(p.4) < CLAIM_CONFIRM_MS);
    let Some(i) = s
        .claims_typed
        .iter()
        .position(|p| p.0 == add && p.2 == x && p.3 == z)
    else {
        return Ok(None);
    };
    let Some((_, dimension, _, _, _)) = s.claims_typed.remove(i) else {
        return Ok(None);
    };
    let own = s.own;
    let Some(record) = s.directory.records.get(&own).cloned() else {
        return Ok(None);
    };
    let mut land = record.claims;
    let claim = runtime::Claim { dimension, x, z };
    if add {
        if !land.contains(&claim) {
            land.push(claim);
        }
    } else {
        land.retain(|c| *c != claim);
    }
    let name = s.name.clone();
    if !s.directory.local(own, &name, &record.key, land.clone())? {
        return Ok(None);
    }
    mark_dirty(s);
    Ok(Some(land))
}

const CLAIM_CONFIRM_MS: u64 = 15_000;

/// A typed `/claim` or `/unclaim`: the chunk the player stands in, kept for its confirmation.
pub fn typed(host: &dyn ClientHost, command: &str) {
    let add = match command.trim() {
        "claim" => true,
        "unclaim" => false,
        _ => return,
    };
    let current = owner(host);
    let Some(player) = host.local_player() else {
        return;
    };
    let Some(position) = player.entity().position(host) else {
        return;
    };
    let Some(dimension) = player.dimension(host).map(|d| d.to_string()) else {
        return;
    };
    state(|s| {
        if !observe_gate(s, current.as_ref()) {
            return;
        }
        let now = s.clock.elapsed().as_millis() as u64;
        if s.claims_typed.len() >= 16 {
            s.claims_typed.pop_front();
        }
        s.claims_typed.push_back((
            add,
            dimension,
            position[0].floor() as i32 & !15,
            position[2].floor() as i32 & !15,
            now,
        ));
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
    fn a_typed_claim_is_recorded_only_for_its_confirmed_chunk() {
        let mut s = ready_state();
        s.directory.local(42, "Me", "", Vec::new()).unwrap();
        s.claims_typed
            .push_back((true, "minecraft:overworld".into(), 32, -16, 0));
        assert_eq!(confirm(&mut s, true, 16, -16, 10), Ok(None));
        assert_eq!(confirm(&mut s, false, 32, -16, 10), Ok(None));
        let land = confirm(&mut s, true, 32, -16, 10).unwrap().unwrap();
        assert_eq!(land.len(), 1);
        assert_eq!(land[0].dimension, "minecraft:overworld");
        assert!(s.dirty && s.claims_typed.is_empty());
        s.claims_typed
            .push_back((false, "minecraft:overworld".into(), 32, -16, 0));
        assert_eq!(confirm(&mut s, false, 32, -16, CLAIM_CONFIRM_MS), Ok(None));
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
        live.saving_write = 77;
        let current = tag(&live).unwrap();
        let stale = DiskResult {
            tag: Tag {
                generation: current.generation - 1,
                ..current.clone()
            },
            write: 77,
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        assert_eq!(apply_save(&mut live, &stale, Language::English), None);
        assert!(live.saving, "a stale result must not finish the live save");
        assert!(live.warning.is_none());
        // A same-tag result from another write attempt is not this snapshot's confirmation.
        let other_write = DiskResult {
            tag: current.clone(),
            write: 76,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(apply_save(&mut live, &other_write, Language::English), None);
        assert!(live.saving && live.saving_write == 77);
        let failed = DiskResult {
            tag: current.clone(),
            write: 77,
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        let warning = apply_save(&mut live, &failed, Language::English).unwrap();
        assert!(warning.contains("disk full"));
        assert!(!live.saving, "the live save finished, failed");
        assert_eq!(live.saving_write, 0);
        assert!(live.warning.is_some());
        assert!(
            live.pending_save.is_some(),
            "failed snapshot kept for retry"
        );
        assert_eq!(live.backoff_ms, SAVE_RETRY_MIN_MS);
        assert!(live.retry_at_ms >= SAVE_RETRY_MIN_MS);
        // Retry waits for the backoff, then hands the kept snapshot to the worker.
        let (sender, jobs) = sync_channel::<Job>(1);
        dispatch_save(&mut live, Some(&sender), Language::English);
        assert!(!live.saving, "backoff has not elapsed yet");
        live.retry_at_ms = 0;
        dispatch_save(&mut live, Some(&sender), Language::English);
        assert!(live.saving && live.pending_save.is_some());
        let retry_write = match jobs.try_recv() {
            Ok(Job::Save(_, write, _)) => write,
            _ => panic!("expected a retry save"),
        };
        assert_eq!(live.saving_write, retry_write);
        let ok = DiskResult {
            tag: current,
            write: retry_write,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(apply_save(&mut live, &ok, Language::English), None);
        assert!(!live.saving);
        assert_eq!(live.saving_write, 0);
        assert!(
            live.pending_save.is_none(),
            "a confirmed save clears the snapshot"
        );
        assert_eq!(live.backoff_ms, 0);
    }

    #[test]
    fn exit_queue_coalesces_by_path_scope_and_reports_capacity_eviction() {
        let mut queue = ExitQueue::default();
        let mut tags = Vec::new();
        for i in 0..EXIT_QUEUE {
            let tag = Tag {
                generation: i as u64 + 1,
                owner: owner(42, 2, "play.example"),
                path: PathBuf::from(format!("land-{i}.json")),
                scope: format!("scope-{i}"),
            };
            assert!(
                queue
                    .push(tag.clone(), model::Directory::default())
                    .is_none()
            );
            tags.push(tag);
        }
        assert_eq!(queue.len(), EXIT_QUEUE);
        // Same exact path/scope coalesces into the newest snapshot instead of using capacity.
        let newer = Tag {
            generation: 99,
            owner: owner(42, 3, "play.example"),
            path: tags[0].path.clone(),
            scope: tags[0].scope.clone(),
        };
        let mut newer_directory = model::Directory::default();
        assert!(
            newer_directory
                .local(
                    42,
                    "Me",
                    "",
                    vec![runtime::Claim {
                        dimension: "minecraft:overworld".into(),
                        x: 0,
                        z: 0,
                    }],
                )
                .unwrap()
        );
        assert!(queue.push(newer.clone(), newer_directory.clone()).is_none());
        assert_eq!(queue.len(), EXIT_QUEUE);
        assert!(
            queue
                .records
                .iter()
                .any(|r| r.tag == newer && r.directory.records.len() == 1)
        );
        assert!(!queue.records.iter().any(|r| r.tag == tags[0]));
        // A distinct fifth scope evicts the oldest entry with an explicit reported tag.
        let extra = Tag {
            generation: 100,
            owner: owner(42, 2, "play.example"),
            path: PathBuf::from("land-extra.json"),
            scope: "extra".into(),
        };
        let evicted = queue
            .push(extra, model::Directory::default())
            .expect("capacity eviction is reported");
        assert_eq!(evicted, tags[1]);
        assert_eq!(queue.len(), EXIT_QUEUE);
    }

    #[test]
    fn an_accepted_exit_save_that_fails_is_retried_with_bounded_backoff() {
        let mut queue = ExitQueue::default();
        let live = ready_state();
        let tag = tag(&live).unwrap();
        let (sender, jobs) = sync_channel::<Job>(2);
        let t0 = Instant::now();
        assert!(
            queue
                .push(tag.clone(), model::Directory::default())
                .is_none()
        );
        assert_eq!(queue.dispatch(Some(&sender), t0), 1);
        assert!(queue.records[0].in_flight);
        let first_write = match jobs.try_recv() {
            Ok(Job::Save(_, write, _)) => write,
            _ => panic!("expected exit save"),
        };
        assert_eq!(queue.records[0].write, first_write);
        // A result for another attempt with the same tag cannot release this exit snapshot.
        let wrong = DiskResult {
            tag: tag.clone(),
            write: first_write + 1000,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(queue.absorb(&wrong, t0), ExitOutcome::Unknown);
        assert!(!queue.is_empty() && queue.records[0].in_flight);
        let failed = DiskResult {
            tag: tag.clone(),
            write: first_write,
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        match queue.absorb(&failed, t0) {
            ExitOutcome::Failed { error, retry_ms } => {
                assert!(error.contains("disk full"));
                assert_eq!(retry_ms, EXIT_RETRY_MIN_MS);
            }
            _ => panic!("failed exit save must keep its record"),
        }
        assert!(!queue.records[0].in_flight);
        assert!(!queue.is_empty());
        assert!(queue.blocks_path(&tag.path));
        let before = t0 + std::time::Duration::from_millis(EXIT_RETRY_MIN_MS - 1);
        assert_eq!(queue.dispatch(Some(&sender), before), 0, "backoff not due");
        let due = t0 + std::time::Duration::from_millis(EXIT_RETRY_MIN_MS);
        assert_eq!(
            queue.dispatch(Some(&sender), due),
            1,
            "retried after backoff"
        );
        let retry_write = match jobs.try_recv() {
            Ok(Job::Save(_, write, _)) => write,
            _ => panic!("expected retry exit save"),
        };
        assert_ne!(retry_write, first_write, "each attempt has its own id");
        let ok = DiskResult {
            tag,
            write: retry_write,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(queue.absorb(&ok, t0), ExitOutcome::Done);
        assert!(queue.is_empty());
        assert!(!queue.blocks_path(&live.path));
    }

    #[test]
    fn active_s1_ok_cannot_confirm_exited_s2_and_s2_err_keeps_retry() {
        let (sender, jobs) = sync_channel::<Job>(4);
        let mut live = ready_state();
        // S1: a live save attempt is in flight.
        mark_dirty(&mut live);
        dispatch_save(&mut live, Some(&sender), Language::English);
        let w1 = match jobs.try_recv() {
            Ok(Job::Save(tag1, write, _)) => {
                assert_eq!(tag1, tag(&live).unwrap());
                write
            }
            _ => panic!("expected S1 save"),
        };
        assert!(live.saving && live.saving_write == w1);
        // S2: a newer mutation while S1 is still in flight leaves the live state dirty.
        assert!(
            live.directory
                .local(
                    live.own,
                    "Me",
                    "",
                    vec![runtime::Claim {
                        dimension: "minecraft:overworld".into(),
                        x: 16,
                        z: 0,
                    }],
                )
                .unwrap()
        );
        mark_dirty(&mut live);
        assert!(live.dirty);
        let shared_tag = tag(&live).unwrap();
        // Scope exit queues S2 with the same Tag and dispatches its own write attempt.
        let mut queue = ExitQueue::default();
        assert!(
            queue
                .push(shared_tag.clone(), live.directory.clone())
                .is_none()
        );
        let t0 = Instant::now();
        assert_eq!(queue.dispatch(Some(&sender), t0), 1);
        let w2 = match jobs.try_recv() {
            Ok(Job::Save(tag2, write, _)) => {
                assert_eq!(tag2, shared_tag);
                write
            }
            _ => panic!("expected S2 save"),
        };
        assert_ne!(w1, w2, "each save attempt has its own write id");
        // S1's Ok arrives first with the same Tag but its own write id: S2 stays tracked.
        let s1_ok = DiskResult {
            tag: shared_tag.clone(),
            write: w1,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(queue.absorb(&s1_ok, t0), ExitOutcome::Unknown);
        assert!(!queue.is_empty());
        assert!(
            queue.blocks_path(&shared_tag.path),
            "S2 is not confirmed by S1"
        );
        // S2 then fails: its record stays and retries with backoff; a Load still waits.
        let s2_err = DiskResult {
            tag: shared_tag.clone(),
            write: w2,
            kind: DiskResultKind::Save(Err("disk full".into())),
        };
        match queue.absorb(&s2_err, t0) {
            ExitOutcome::Failed { error, retry_ms } => {
                assert!(error.contains("disk full"));
                assert_eq!(retry_ms, EXIT_RETRY_MIN_MS);
            }
            _ => panic!("S2 failure must keep its record"),
        }
        assert!(!queue.is_empty());
        assert!(queue.blocks_path(&shared_tag.path));
    }

    #[test]
    fn a_reentered_scope_waits_for_its_deferred_exit_snapshot_before_loading() {
        let mut queue = ExitQueue::default();
        let live = ready_state();
        let tag = tag(&live).unwrap();
        let path = tag.path.clone();
        // Worker queue occupied: the exiting snapshot stays deferred, not sent.
        let (full, occupied) = sync_channel::<Job>(1);
        assert!(full.try_send(Job::Load(tag.clone())).is_ok());
        assert!(
            queue
                .push(tag.clone(), model::Directory::default())
                .is_none()
        );
        assert_eq!(queue.dispatch(Some(&full), Instant::now()), 0, "queue full");
        assert!(queue.blocks_path(&path), "a Load for this path must wait");
        // Space opens: the Save is queued; no Load may precede it and the path stays blocked
        // until the worker confirms the write.
        let (sender, jobs) = sync_channel::<Job>(2);
        assert_eq!(queue.dispatch(Some(&sender), Instant::now()), 1);
        let write = match jobs.try_recv() {
            Ok(Job::Save(_, write, _)) => write,
            _ => panic!("expected exit save"),
        };
        assert!(
            jobs.try_recv().is_err(),
            "no Load ahead of the exiting Save"
        );
        assert!(queue.blocks_path(&path));
        let ok = DiskResult {
            tag,
            write,
            kind: DiskResultKind::Save(Ok(())),
        };
        assert_eq!(queue.absorb(&ok, Instant::now()), ExitOutcome::Done);
        assert!(!queue.blocks_path(&path));
        let _ = occupied.try_recv();
    }

    #[test]
    fn an_old_completed_load_on_the_first_new_owner_tick_cannot_restore_into_the_new_session() {
        let old_owner = owner(42, 2, "play.example");
        let mut old_directory = model::Directory::default();
        assert!(
            old_directory
                .local(
                    42,
                    "Me",
                    "",
                    vec![runtime::Claim {
                        dimension: "minecraft:overworld".into(),
                        x: 0,
                        z: 0,
                    }],
                )
                .unwrap()
        );
        let mut live = State {
            owner: Some(old_owner.clone()),
            generation: 3,
            scope: "old#42".into(),
            own: 42,
            name: "Me".into(),
            path: PathBuf::from("land-old.json"),
            directory: old_directory.clone(),
            ready: true,
            initialized: true,
            ..State::default()
        };
        let old_result = DiskResult {
            tag: tag(&live).unwrap(),
            write: 0,
            kind: DiskResultKind::Load(Ok(old_directory)),
        };
        // First tick of a new account/world/instance path: tick adopts before applying results.
        let new_owner = owner(43, 5, "play.example");
        assert!(adopt_live(
            &mut live,
            &new_owner,
            "new#43",
            43,
            "Other".into(),
            PathBuf::from("land-new.json"),
            None,
        ));
        assert_eq!(live.owner.as_ref(), Some(&new_owner));
        assert!(!live.ready && live.directory.records.is_empty());
        // The old completed Load arrives now; it must not complete the new scope or restore land.
        assert_eq!(apply_load(&mut live, &old_result, Language::English), None);
        assert!(!live.ready, "an old load must not complete the new scope");
        assert!(live.directory.records.is_empty());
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
            write: 0,
            kind: DiskResultKind::Load(Err("corrupt".into())),
        };
        assert_eq!(apply_load(&mut live, &stale, Language::English), None);
        assert!(!live.ready, "stale load must not initialize this instance");
        let corrupt = DiskResult {
            tag: current,
            write: 0,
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
