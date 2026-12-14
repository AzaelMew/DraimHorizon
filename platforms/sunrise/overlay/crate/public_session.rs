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
