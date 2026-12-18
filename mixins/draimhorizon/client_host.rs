#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSession {
    pub address: String,
    pub uuid: u128,
    pub name: String,
}

impl RemoteSession {
    /// Keep the persisted per-account scope spelling used by existing clients.
    pub fn scope(&self) -> String {
        format!("{}#{:032x}", self.address.to_ascii_lowercase(), self.uuid)
    }
}

pub trait SessionHost {
    fn remote_session(&self) -> Option<RemoteSession>;
    fn session_players(&mut self) -> Vec<(u128, String)>;
    fn session_notice(&mut self, text: &str);
}

/// A session boundary invalidates transient work even when the next session is not ready yet.
#[derive(Default)]
pub struct SessionBoundary {
    scope: Option<String>,
}

impl SessionBoundary {
    pub fn observe(&mut self, session: Option<&RemoteSession>) -> bool {
        let next = session.map(RemoteSession::scope);
        if self.scope == next {
            return false;
        }
        self.scope = next;
        true
    }

    pub fn clear(&mut self) {
        self.scope = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(address: &str, uuid: u128) -> RemoteSession {
        RemoteSession {
            address: address.into(),
            uuid,
            name: "Player".into(),
        }
    }

    #[test]
    fn scope_preserves_the_existing_address_and_account_key() {
        assert_eq!(
            session("PLAY.Example:25565", 42).scope(),
            "play.example:25565#0000000000000000000000000000002a"
        );
    }

    #[test]
    fn transitions_invalidate_on_disconnect_realm_and_account_changes() {
        let mut boundary = SessionBoundary::default();
        let first = session("play.example", 42);
        assert!(!boundary.observe(None));
        assert!(boundary.observe(Some(&first)));
        assert!(!boundary.observe(Some(&session("PLAY.EXAMPLE", 42))));
        let mut renamed = first.clone();
        renamed.name = "Other name".into();
        assert!(!boundary.observe(Some(&renamed)));
        assert!(boundary.observe(Some(&session("other.example", 42))));
        assert!(boundary.observe(Some(&session("other.example", 43))));
        assert!(boundary.observe(None));
        assert!(!boundary.observe(None));
        assert!(boundary.observe(Some(&first)));
        boundary.clear();
        assert!(!boundary.observe(None));
    }
}
