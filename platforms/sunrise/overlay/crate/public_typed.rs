use crate::{outgoing, public_claims, public_claims_memory, public_outgoing, public_teleport, public_trust, runtime, typed_commands};
use mod_api::{ClientHost, ScreenView};
use std::sync::atomic::{AtomicBool, Ordering};

static CLOSE: AtomicBool = AtomicBool::new(false);

pub fn key(host: &mut dyn ClientHost, screen: &ScreenView<'_>, key: &str, repeat: bool) -> bool {
    if screen.id != "chat" || repeat || !typed_commands::ENTER_KEYS.contains(&key) {
        return false;
    }
    let Some(line) = typed_commands::submitted() else {
        return false;
    };
    let Some(command) = line.strip_prefix('/') else {
        return false;
    };
    if !host.on(runtime::ID) {
        return false;
    }
    public_teleport::typed(command);
    public_trust::manual(command);
    public_claims::typed(command);
    public_claims_memory::typed(&*host, command);
    let Some((prefix, body)) = outgoing::whisper(&line) else {
        return false;
    };
    if outgoing::bind_reply(prefix, None).as_deref() != Some(prefix)
        || !public_outgoing::reply(host, prefix, body)
    {
        return false;
    }
    let _ = host.open_chat("");
    CLOSE.store(true, Ordering::Relaxed);
    true
}

pub fn tick(host: &mut dyn ClientHost) {
    if CLOSE.swap(false, Ordering::Relaxed)
        && host.observed_screen_id().is_some_and(|screen| screen.id == "chat")
    {
        host.close_screen();
    }
}

pub fn reset() {
    CLOSE.store(false, Ordering::Relaxed);
    typed_commands::clear();
}
