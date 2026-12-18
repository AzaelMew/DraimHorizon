use crate::client_host::{RemoteSession, SessionHost};
use mod_api::ClientHost;

pub struct PublicSession<'a>(pub &'a mut dyn ClientHost);

/// Prefer the complete, session-bound native list. The public fallback is explicitly partial.
pub fn players(host: &dyn ClientHost) -> (Vec<(u128, String)>, bool) {
    if let Some(rows) = crate::frame_bridge::roster(host) {
        return ((*rows).clone(), true);
    }
    let mut players = Vec::new();
    if let Some(tab) = host.client_session().client_tab_list().ok().flatten() {
        let _ = tab.visit_entries(&mut |entry| {
            if players.len() < 80 { players.push((entry.uuid(), entry.name().to_owned())); }
            core::ops::ControlFlow::Continue(())
        });
    }
    (players, false)
}

impl SessionHost for PublicSession<'_> {
    fn remote_session(&self) -> Option<RemoteSession> {
        if !self.0.on("draimhorizon") {
            return None;
        }
        let server = self.0.client_session().client_server()?;
        let address = server.address?;
        if server.integrated_local || address.is_empty() {
            return None;
        }
        let uuid = self.0.local_player()?.uuid();
        let name = players(&*self.0).0.into_iter().find(|(id, _)| *id == uuid).map(|(_, name)| name);
        Some(RemoteSession {
            address: address.to_owned(),
            uuid,
            name: name?,
        })
    }

    fn session_players(&mut self) -> Vec<(u128, String)> {
        players(&*self.0).0
    }

    fn session_notice(&mut self, text: &str) {
        let _ = self.0.chat_line(mod_api::Text::literal(text));
    }
}

/// Read the same account/realm files as the native adapter, without opening a transport yet.
pub fn initialize(host: &mut dyn ClientHost, session: &RemoteSession) {
    let scope = session.scope();
    if crate::client_state::state(|state| state.scope == scope) {
        return;
    }
    // Owner-bound settings can be unavailable before registration/context installation.
    let Some(auto_relay) = crate::mod_entry::relay_autoconnect(host) else {
        return;
    };
    let root = host.config_dir().join("claim_borders");
    for error in crate::client_state::initialize(scope, session.uuid, root, auto_relay, true) {
        PublicSession(host).session_notice(&format!("[DraimHorizon] {error}"));
    }
}
