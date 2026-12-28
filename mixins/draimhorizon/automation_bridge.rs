// Baritone is no longer part of this mod. What other parts of the mod asked of it stays here under
// the same names, so they keep working without it: the farm's and mining's walkers use their own
// walking (`engine` is false), nothing is ever walking for them here, and every Baritone request
// is refused.
use super::Game;
use std::cell::RefCell;

type Pos = [i32; 3];

/// Why a Baritone request does nothing.
const REMOVED: &str = "Baritone is not supported in this mod";

/// What the Baritone tab showed; always empty now.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub process: Option<String>,
    pub segment: Option<f64>,
    pub goal: Option<f64>,
    pub paused: bool,
    pub values: Vec<i32>,
}

/// Whether the farm's and mining's walking is Baritone's: never.
pub fn engine(_game: &Game<'_>) -> bool {
    false
}
/// A Baritone walk to `goal`: refused.
pub fn walk_to(
    _game: &Game<'_>,
    _owner: &'static str,
    _goal: Pos,
    _radius: i32,
    _overrides: &'static [(&'static str, &'static str)],
    _distance: f64,
) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn walking_for(_owner: &str) -> bool {
    false
}
pub fn take_result(_owner: &str) -> Option<bool> {
    None
}
pub fn walking() -> bool {
    false
}
pub fn walk_cancel() {}
pub fn tick(_game: &mut Game<'_>) {}

thread_local! {
    /// The last action key's notice ("Pause", "Stop"...), for whoever shows it.
    static NOTICE: RefCell<Option<(String, std::time::Instant)>> = const { RefCell::new(None) };
}
/// Notes what an action key did.
pub fn notice(ru: &str, en: &str) {
    let text = crate::game::claim_borders_chat_view::current_language()
        .text(ru, en)
        .to_owned();
    NOTICE.with_borrow_mut(|n| *n = Some((text, std::time::Instant::now())));
}
/// Baritone's line at the top of the screen: there is none.
pub fn hud(_game: &Game<'_>, _batch: &mut horizon_client::hud::HudBatch) {}

pub fn mine_start(_game: &mut Game<'_>, _names: Vec<String>) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn elytra(_game: &mut Game<'_>, _at: [i32; 3]) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn tunnel(
    _game: &mut Game<'_>,
    _length: u16,
    _width: u8,
    _height: u8,
    _floor: bool,
) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn bridge(_game: &mut Game<'_>, _length: u16, _width: u8) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn drain(
    _game: &mut Game<'_>,
    _config: super::claim_borders_draining::Config,
) -> Result<(), String> {
    Err(REMOVED.into())
}
pub fn paused(_game: &mut Game<'_>) -> bool {
    false
}
pub fn busy() -> bool {
    false
}
pub fn snapshot() -> Snapshot {
    Snapshot::default()
}
pub fn set_setting(_game: &mut Game<'_>, _index: usize, _value: i32) -> Result<(), String> {
    Err(REMOVED.into())
}
