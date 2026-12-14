use crate::client_host::{RemoteSession, SessionHost};
use mod_api::ClientHost;

pub struct PublicSession<'a>(pub &'a mut dyn ClientHost);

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
        let tab = self.0.client_session().client_tab_list().ok()??;
        let mut name = None;
        let _ = tab.visit_entries(&mut |entry| {
            if entry.uuid() == uuid {
                name = Some(entry.name().to_owned());
                core::ops::ControlFlow::Break(())
            } else {
                core::ops::ControlFlow::Continue(())
            }
        });
        Some(RemoteSession {
            address: address.to_owned(),
            uuid,
            name: name?,
        })
    }

    fn session_players(&mut self) -> Vec<(u128, String)> {
        let Some(tab) = self.0.client_session().client_tab_list().ok().flatten() else {
            return Vec::new();
        };
        let mut players = Vec::new();
        let _ = tab.visit_entries(&mut |entry| {
            players.push((entry.uuid(), entry.name().to_owned()));
            core::ops::ControlFlow::Continue(())
        });
        players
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
