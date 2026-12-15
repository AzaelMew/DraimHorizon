//! Claim memory on the public Sunrise path: on Horizon SMP the shared land directory is loaded
//! for the account/server scope (the same `land-<hash>.json`), cached own claims are restored so
//! the minimap shows them at once, and an uncached connection asks the server for the background
//! `/claims` reply through `public_claims`. A server claim list updates that record; peers on the
//! current relay connection exchange `[DHC1]` pages through `relay_dispatch`.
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
    sync::{Mutex, OnceLock},
    time::Instant,
};

struct State {
    scope: String,
    own: u128,
    name: String,
    path: PathBuf,
    directory: model::Directory,
    writable: bool,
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
            scope: String::new(),
            own: 0,
            name: String::new(),
            path: PathBuf::new(),
            directory: model::Directory::default(),
            writable: true,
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

fn save(s: &mut State) {
    if s.writable
        && let Err(e) = s.directory.save(&s.path, &s.scope)
    {
        s.warning = Some(match language() {
            Language::Russian => format!("[Клеймы] Кеш не сохранён: {e}"),
            Language::English => format!("[Claims] Cache not saved: {e}"),
        });
    }
}

fn now(s: &State) -> u64 {
    s.clock.elapsed().as_millis() as u64
}

pub fn reset() {
    state(|s| *s = State::default());
}

pub fn network_reset() {
    state(|s| s.sent.clear());
}

/// Cached own claims from the directory, if this scope loaded them.
pub fn own() -> Option<Vec<runtime::Claim>> {
    state(|s| s.directory.records.get(&s.own).map(|r| r.claims.clone()))
}

/// Once a client tick: load the scope's directory, restore or request own land, announce the
/// latest own record to the relay peers and take their pages.
pub fn tick(host: &mut dyn ClientHost) {
    if !host.on(runtime::ID) {
        reset();
        return;
    }
    let remote = PublicSession(host).remote_session();
    let Some(remote) = remote else {
        reset();
        return;
    };
    if !runtime::is_horizon_smp(&remote.address) {
        reset();
        return;
    }
    let scope = remote.scope();
    let own = remote.uuid;
    let name = remote.name.clone();
    let mut notices: Vec<String> = Vec::new();
    if state(|s| s.scope != scope) {
        let hash = map_history::hash(scope.as_bytes());
        let path = host
            .config_dir()
            .join("claim_borders")
            .join(format!("land-{hash:016x}.json"));
        let loaded = model::Directory::load(&path, &scope);
        let (land, error) = state(|s| {
            *s = State {
                scope: scope.clone(),
                own,
                name: name.clone(),
                path,
                ..State::default()
            };
            match loaded {
                Ok(directory) => {
                    s.directory = directory;
                    (
                        s.directory.records.get(&own).map(|r| r.claims.clone()),
                        None,
                    )
                }
                Err(e) => {
                    s.writable = false;
                    let message = match language() {
                        Language::Russian => format!("[Клеймы] Кеш повреждён: {e}"),
                        Language::English => format!("[Claims] Cache is corrupted: {e}"),
                    };
                    s.warning = Some(message.clone());
                    (None, Some(message))
                }
            }
        });
        claim_replies::bind(&scope);
        if let Some(land) = land {
            runtime::with_state(|s| s.restore(land));
        } else {
            // No cached land for this scope: request the background `/claims` reply once.
            if let Some(error) = crate::public_claims::refresh(&mut *host, Some(&scope)) {
                notices.push(format!("[Claims] {error}"));
            }
        }
        if let Some(error) = error {
            notices.push(error);
        }
    }
    let identity = relay_dispatch::own_identity();
    let peers = {
        let mut session = PublicSession(&mut *host);
        relay_dispatch::feature_peers(&mut session)
    };
    let (out, warning) = state(|s| {
        if identity.len() == 24
            && let Some(record) = s.directory.records.get(&s.own).cloned()
            && (record.key != identity || record.name != s.name)
        {
            if let Ok(true) = s.directory.local(s.own, &s.name, &identity, record.claims) {
                save(s);
            }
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
    if let Some((code, body, revision, page)) = out
        && relay_dispatch::feature_send(&code, &body)
    {
        state(|s| {
            if revision == 0 {
                s.wanted.remove(&code);
            } else {
                s.sent.insert(code, (revision, page + 1));
            }
        });
    }
    for line in notices {
        let _ = host.chat_line(mod_api::Text::literal(&line));
    }
}

/// A server line before it is shown, once the chat state parsed it: a complete claim list
/// updates this scope's own record, so the peers get the new pages.
pub fn observe(system: bool, line: &str) {
    if !system || line.len() > 262144 {
        return;
    }
    let text = runtime::strip_formatting(line);
    let text = text.trim();
    let complete = runtime::with_state(|s| s.shared_claims());
    state(|s| {
        if s.scope.is_empty() {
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
                Ok(true) => save(s),
                Err(e) => s.warning = Some(e),
                _ => {}
            }
        }
    });
}

/// A `[DHC1]` relay frame: pages of a peer's claim list, accepted only from a peer listed on
/// this server under its name.
pub fn receive(peer: &Peer, body: &str, tab: &[(u128, String)]) {
    if !tab
        .iter()
        .any(|(id, name)| *id == peer.uuid && name.eq_ignore_ascii_case(&peer.name))
    {
        return;
    }
    state(|s| {
        if body == "[DHC1] ?" {
            s.sent.remove(&peer.code);
            return;
        }
        if s.scope.is_empty() || peer.uuid == s.own {
            return;
        }
        let time = now(s);
        match s
            .directory
            .receive(peer.uuid, &peer.name, &peer.code, body, time)
        {
            Ok(true) => save(s),
            Err(e) => {
                s.warning = Some(format!(
                    "{} {}",
                    language().text("[Клеймы]", "[Claims]"),
                    model::Directory::error_text(&e, language())
                ))
            }
            _ => {}
        }
    });
}

/// Forgets every other owner and asks the peers for their pages again.
pub fn clear_others() {
    state(|s| {
        let own = s.own;
        s.directory.forget_others(own);
        s.pull = true;
        save(s);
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
}
