//! Auto `/trust` on the public Sunrise path, as the native auto-trust view: on Horizon SMP each
//! online friend is trusted once per account/server, recorded in the same `trust-<hash>.json`
//! cache, and only the acknowledgement of the mod's own request is hidden (Economy quiet).
use crate::{
    auto_trust as model, claim_replies::Replies, client_host::SessionHost,
    public_session::PublicSession, runtime,
};
use mod_api::ClientHost;
use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The `auto_trust` setting is re-read this often, not every tick.
const SETTING_EVERY: Duration = Duration::from_secs(2);
/// At most one automatic `/trust` this often.
const SEND_EVERY_MS: u64 = 1500;

struct State {
    scope: String,
    path: PathBuf,
    trust: model::Trust,
    clock: Instant,
    writable: bool,
    last: u64,
    enabled: bool,
    enabled_at: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            scope: String::new(),
            path: PathBuf::new(),
            trust: model::Trust::default(),
            clock: Instant::now(),
            writable: true,
            last: 0,
            enabled: true,
            enabled_at: None,
        }
    }
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut S
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}

/// Kept apart from `State`, which is rebuilt when a scope loads.
static REPLIES: Mutex<Replies> = Mutex::new(Replies::new());

fn replies<T>(f: impl FnOnce(&mut Replies) -> T) -> T {
    f(&mut REPLIES.lock().unwrap_or_else(|e| e.into_inner()))
}

fn clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn reset() {
    state(|s| *s = State::default());
    replies(Replies::leave);
}

pub fn manual(command: &str) {
    let command = command.trim();
    if command.starts_with("trust ") || command.starts_with("untrust ") {
        replies(|r| r.manual(clock()));
    }
    if !command.starts_with("untrust ") {
        return;
    }
    let friends = friends();
    state(|s| {
        s.trust.manual(command, &friends);
        if s.writable && !s.scope.is_empty() {
            let _ = s.trust.save(&s.path, &s.scope);
        }
    });
}

/// A server line: an acknowledgement of the pending request records the grant.
pub fn server(line: &str) {
    let text = runtime::strip_formatting(line);
    let accepted = state(|s| {
        let accepted = s.trust.reply(text.trim());
        if accepted && s.writable && !s.scope.is_empty() {
            let _ = s.trust.save(&s.path, &s.scope);
        }
        accepted
    });
    if accepted {
        replies(|r| r.recognize(&text));
    }
}

/// A shown message: true when it acknowledges the mod's own automatic request.
pub fn deliver(line: &str) -> bool {
    deliver_quiet(line, crate::public_claims::quiet())
}

fn deliver_quiet(line: &str, quiet: bool) -> bool {
    replies(|r| r.deliver(&runtime::strip_formatting(line), quiet, clock()))
}

fn enabled(host: &dyn ClientHost) -> bool {
    let due = state(|s| s.enabled_at.is_none_or(|at| at.elapsed() >= SETTING_EVERY));
    if due {
        let path = crate::data_storage::settings_data_dir(|| {
            host.instance_dir()
                .join("sunrise-mods/.sunrise-mod-data")
                .join(runtime::SETTINGS_ID)
        })
        .join("auto_trust");
        let on =
            crate::public_claims::read_bounded(&path).is_none_or(|value| value.trim() != "false");
        state(|s| {
            s.enabled = on;
            s.enabled_at = Some(Instant::now());
        });
    }
    state(|s| s.enabled)
}

fn friends() -> Vec<(u128, String)> {
    crate::client_state::state(|c| {
        c.party
            .as_ref()
            .map(|p| p.friends().into_iter().map(|f| (f.uuid, f.name)).collect())
            .unwrap_or_default()
    })
}

fn notice(host: &mut dyn ClientHost, error: &str) {
    let language = crate::public_chat::state(|s| s.settings.language);
    let text = match language {
        crate::language::Language::Russian => format!("[Друзья] Авто /trust остановлен: {error}"),
        crate::language::Language::English => format!("[Friends] Auto /trust stopped: {error}"),
    };
    let _ = host.chat_line(mod_api::Text::literal(&text));
}

/// The client tick: loads the scope's grants and sends at most one automatic `/trust`.
pub fn tick(host: &mut dyn ClientHost) {
    if !host.on(runtime::ID) || !enabled(&*host) {
        replies(Replies::leave);
        return;
    }
    let Some(session) = PublicSession(host).remote_session() else {
        replies(Replies::leave);
        return;
    };
    if !runtime::is_horizon_smp(&session.address) {
        replies(Replies::leave);
        return;
    }
    let scope = session.scope();
    replies(|r| r.bind(&scope));
    if state(|s| s.scope != scope) {
        let hash = crate::map_history::hash(scope.as_bytes());
        let path = host
            .config_dir()
            .join("claim_borders")
            .join(format!("trust-{hash:016x}.json"));
        let loaded = model::Trust::load(&path, &scope);
        let error = state(|s| {
            *s = State {
                scope,
                path,
                enabled: s.enabled,
                enabled_at: s.enabled_at,
                ..State::default()
            };
            match loaded {
                Ok(trust) => {
                    s.trust = trust;
                    None
                }
                Err(e) => {
                    s.writable = false;
                    s.trust.failed = true;
                    Some(e)
                }
            }
        });
        if let Some(error) = error {
            notice(host, &error);
        }
    }
    let friends = friends();
    let online = PublicSession(host).session_players();
    let busy = replies(|r| r.busy(clock()));
    let command = state(|s| {
        let now = s.clock.elapsed().as_millis() as u64;
        if busy || now.saturating_sub(s.last) < SEND_EVERY_MS {
            return None;
        }
        let command = s.trust.next(&friends, &online, now);
        if command.is_some() {
            s.last = now;
        }
        command
    });
    if let Some(command) = command {
        // Hide the reply only if the command really went out.
        if host.send_chat(&format!("/{command}")).is_ok() {
            replies(|r| r.arm(clock()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRIEND: u128 = 0xabc;
    const GRANT: &str = "Steve may now build and open things on your land.";

    #[test]
    fn only_the_acknowledgement_of_the_automatic_request_is_hidden_and_recorded() {
        reset();
        state(|s| {
            s.writable = false;
            s.trust.pending = Some(model::Pending {
                uuid: FRIEND,
                name: "Steve".into(),
                at: 0,
            });
        });
        assert!(replies(|r| r.arm(clock())));
        server("Alex may now build and open things on your land.");
        assert!(!deliver_quiet(
            "Alex may now build and open things on your land.",
            true
        ));
        server(GRANT);
        assert!(deliver_quiet(GRANT, true));
        assert!(state(|s| s.trust.granted.contains(&FRIEND)));
        server(GRANT);
        assert!(
            !deliver_quiet(GRANT, true),
            "a later identical line is shown"
        );
        reset();
    }
}
