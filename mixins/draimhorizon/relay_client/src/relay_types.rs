// Transport-independent relay events shared with public lifecycle controllers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub code: String,
    pub uuid: u128,
    pub name: String,
}
#[derive(Clone, Debug)]
pub enum Event {
    Connected { code: String },
    Peers(Vec<Peer>),
    Message { peer: Peer, body: String },
    Disconnected { reason: String },
    Notice { message: String },
}
/// The controller owns cancellation through this handle's Drop implementation.
/// Network work remains in the platform's existing background transport.
pub trait Transport: Send {
    fn try_event(&self) -> Option<Event>;
    fn send(&self, peer_code: &str, body: &str) -> Result<(), String>;
}
