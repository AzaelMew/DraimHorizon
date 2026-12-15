//! Manual helper settings and opt-in inventory swaps through normal menu prediction.
use mod_api::{ClientHost, MenuClick, MenuRef, SwapWith};
use std::{io::Read, path::{Path, PathBuf}, sync::{Mutex, OnceLock, mpsc}, time::{Duration, Instant}};

const ID: &str = "draimhorizon";
const TOTEM: &str = "minecraft:totem_of_undying";
const SWAP_GAP: Duration = Duration::from_millis(350);
const REFILL_FOR: Duration = Duration::from_secs(3);
const REFRESH: Duration = Duration::from_secs(2);
type Stack = (String, u32);
type Inventory = [Option<Stack>; 36];

#[derive(Clone, Copy, Default)]
struct Preferences { totem: bool, fill: bool, protect_vines: bool }

fn enabled(reader: impl Read) -> bool {
    let mut raw = String::new();
    reader.take(65).read_to_string(&mut raw).is_ok() && raw.len() <= 64 && raw.trim() == "true"
}
fn preferences(path: &Path) -> Preferences {
    let read = |key| std::fs::File::open(path.join(key)).map(enabled).unwrap_or(false);
    Preferences { totem: read("auto_totem"), fill: read("auto_fill"), protect_vines: read("protect_glow_berries") }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Owner { account: u128, epoch: u64, menu: MenuRef }

#[derive(Default)]
struct Watch {
    seen: [Option<Stack>; 9],
    ran_out: [Option<(String, Instant)>; 9],
    last_swap: Option<Instant>,
}

impl Watch {
    fn ready(&self, now: Instant) -> bool {
        self.last_swap.is_none_or(|at| now.saturating_duration_since(at) >= SWAP_GAP)
    }

    fn plan(&mut self, items: &Inventory, prefs: Preferences, now: Instant) -> Option<(usize, SwapWith)> {
        let ready = self.ready(now);
        let find = |id: &str, from| (from..36).find(|slot| items[*slot].as_ref().is_some_and(|(item, count)| item == id && *count > 0));
        let mut action = None;
        for (hotbar, held) in items.iter().take(9).enumerate() {
            if !prefs.fill {
                self.seen[hotbar] = None;
                self.ran_out[hotbar] = None;
                continue;
            }
            if let Some(held) = held {
                self.seen[hotbar] = Some(held.clone());
                self.ran_out[hotbar] = None;
                continue;
            }
            if let Some((item, 1)) = self.seen[hotbar].take() {
                self.ran_out[hotbar] = Some((item, now));
            }
            let Some((item, since)) = &self.ran_out[hotbar] else { continue; };
            if now.saturating_duration_since(*since) > REFILL_FOR {
                self.ran_out[hotbar] = None;
            } else if ready && action.is_none() {
                action = find(item, 9).map(|slot| (slot, SwapWith::Hotbar(hotbar as u8)));
            }
        }
        action
    }
}

fn totem_slot(items: &Inventory, offhand_empty: bool, enabled: bool) -> Option<usize> {
    (enabled && offhand_empty).then(|| (0..36).find(|slot| {
        items[*slot].as_ref().is_some_and(|(item, count)| item == TOTEM && *count > 0)
    })).flatten()
}

#[derive(Default)]
struct State {
    owner: Option<Owner>,
    watch: Watch,
    path: Option<PathBuf>,
    preferences: Preferences,
    preferences_ready: bool,
    revision: u64,
    checked: Option<Instant>,
    worker: Option<(PathBuf, u64, mpsc::Receiver<Preferences>)>,
}
impl State {
    fn invalidate_preferences(&mut self) {
        self.preferences = Preferences::default();
        self.preferences_ready = false;
        self.revision = self.revision.wrapping_add(1);
        self.checked = None;
        self.observe(None);
    }
    fn accept_preferences(&mut self, path: &Path, revision: u64, prefs: Preferences) {
        if self.path.as_deref() == Some(path) && self.revision == revision {
            self.preferences = prefs;
            self.preferences_ready = true;
        }
    }
    fn saved_preference(&mut self, path: &Path, key: &str, enabled: bool) {
        if self.path.as_deref() != Some(path) || !self.preferences_ready {
            self.invalidate_preferences();
            return;
        }
        match key {
            "auto_totem" => self.preferences.totem = enabled,
            "auto_fill" => self.preferences.fill = enabled,
            "protect_glow_berries" => self.preferences.protect_vines = enabled,
            _ => return,
        }
        self.revision = self.revision.wrapping_add(1);
        self.checked = None;
        self.observe(None);
    }
    fn observe(&mut self, owner: Option<Owner>) {
        if self.owner != owner || owner.is_none() {
            self.watch = Watch::default();
            self.owner = owner;
        }
    }
    fn poll(&mut self, path: PathBuf) {
        if self.path.as_ref() != Some(&path) {
            self.path = Some(path.clone());
            self.invalidate_preferences();
        }
        if let Some((worker_path, revision, receiver)) = &self.worker {
            match receiver.try_recv() {
                Ok(preferences) => {
                    let (worker_path, revision) = (worker_path.clone(), *revision);
                    self.accept_preferences(&worker_path, revision, preferences);
                    self.worker = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.worker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if self.worker.is_some() || self.checked.is_some_and(|at| at.elapsed() < REFRESH) { return; }
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker_path = path.clone();
        if std::thread::Builder::new().name("draimhorizon-helper-settings".into())
            .spawn(move || { let _ = sender.send(preferences(&worker_path)); }).is_ok() {
            self.worker = Some((path, self.revision, receiver));
        }
        self.checked = Some(Instant::now());
    }
}
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut STATE.get_or_init(|| Mutex::new(State::default())).lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn reset() { state(|s| s.observe(None)); }

fn settings_path(host: &dyn ClientHost) -> PathBuf {
    crate::data_storage::settings_data_dir(|| {
        host.instance_dir().join("sunrise-mods/.sunrise-mod-data").join(ID)
    })
}

/// Drawing reads only this instance's completed settings snapshot.
pub fn settings(host: &dyn ClientHost) -> Option<[bool; 3]> {
    let path = settings_path(host);
    state(|s| (s.path.as_ref() == Some(&path) && s.preferences_ready)
        .then_some([s.preferences.totem, s.preferences.fill, s.preferences.protect_vines]))
}

/// Commit a successfully saved menu choice immediately, refusing older in-flight reads.
pub fn preference_saved(host: &dyn ClientHost, key: &str, enabled: bool) {
    let path = settings_path(host);
    state(|s| s.saved_preference(&path, key, enabled));
}

fn owner(host: &dyn ClientHost) -> Option<Owner> {
    if !host.on(ID) || !host.playing() || !host.window_focused() { return None; }
    let player = host.local_player()?;
    let menu = player.container_menu(host)?;
    if menu.kind(host) != Some(None) || menu.slot_count(host) != Some(46) { return None; }
    Some(Owner { account: player.uuid(), epoch: player.entity().epoch().get(), menu })
}

fn menu_slot(inventory_slot: usize) -> usize {
    if inventory_slot < 9 { 36 + inventory_slot } else { inventory_slot }
}

fn snapshot(host: &dyn ClientHost, owner: Owner) -> Option<(Inventory, bool)> {
    let player = host.local_player()?;
    player.with_inventory(host, |view| {
        let mut items: Inventory = std::array::from_fn(|_| None);
        for (slot, item) in items.iter_mut().enumerate() {
            if let Some(stack) = view.get(slot as u32) {
                *item = Some((stack.item().id(host)?.to_owned(), stack.count()));
            }
            // Refuse a different backing layout or an unavailable slot, even without a screen.
            let menu_item = match owner.menu.slot(host, menu_slot(slot))? {
                Some(stack) => Some((stack.item().id(host)?.to_owned(), stack.count())),
                None => None,
            };
            if menu_item != *item { return None; }
        }
        let offhand_empty = view.get(40).is_none();
        if owner.menu.slot(host, 45)?.is_none() != offhand_empty { return None; }
        Some((items, offhand_empty))
    })?
}

pub fn tick(host: &mut dyn ClientHost) {
    let path = settings_path(host);
    state(|s| s.poll(path));
    let actual = owner(host);
    state(|s| s.observe(actual));
    let Some(actual) = actual else { return; };
    if !state(|s| s.preferences_ready && (s.preferences.totem || s.preferences.fill)) { reset(); return; }
    let Some((items, offhand_empty)) = snapshot(host, actual) else { reset(); return; };
    let now = Instant::now();
    let prefs = state(|s| s.preferences);
    if state(|s| s.watch.ready(now))
        && let Some(slot) = totem_slot(&items, offhand_empty, prefs.totem) {
        let _ = swap(host, actual, &items, offhand_empty, slot, SwapWith::Offhand, now);
    }
    // Native helpers observe refill AFTER the totem's predicted swap, even if it failed.
    // A successful move must not invent a previously observed last item in that hotbar slot.
    if owner(host) != Some(actual) { reset(); return; }
    let Some((items, offhand_empty)) = snapshot(host, actual) else { reset(); return; };
    let action = state(|s| s.watch.plan(&items, prefs, now));
    let Some((slot, with)) = action else { return; };
    let _ = swap(host, actual, &items, offhand_empty, slot, with, now);
}

fn swap(host: &mut dyn ClientHost, actual: Owner, items: &Inventory,
    offhand_empty: bool, slot: usize, with: SwapWith, now: Instant) -> bool {
    // No lock spans a host call. Recheck the live owner and inventory immediately before send.
    if owner(host) != Some(actual) || snapshot(host, actual) != Some((items.clone(), offhand_empty)) { return false; }
    if actual.menu.click(host, &[MenuClick::Swap { slot: menu_slot(slot), with }]) {
        state(|s| { if s.owner == Some(actual) { s.watch.last_swap = Some(now); } });
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty() -> Inventory { std::array::from_fn(|_| None) }
    fn stack(id: &str, count: u32) -> Option<Stack> { Some((id.into(), count)) }

    fn owner(account: u128, epoch: u64, generation: u64) -> Owner {
        let entity = mod_api::EntityRef::new(mod_api::WorldEpoch::new(epoch), 1);
        let player = mod_api::__private::game::player_ref(entity, account);
        Owner { account, epoch, menu: mod_api::__private::game::menu_ref(player, 0, generation) }
    }

    #[test]
    fn saved_switches_cannot_be_overwritten_by_an_older_read_or_another_instance() {
        let path = PathBuf::from("instance-a");
        let mut s = State { path: Some(path.clone()), ..State::default() };
        s.accept_preferences(&path, 0, Preferences { totem: true, fill: true, protect_vines: true });
        assert!(s.preferences_ready && s.preferences.totem && s.preferences.fill && s.preferences.protect_vines);
        s.saved_preference(&path, "protect_glow_berries", false);
        s.accept_preferences(&path, 0, Preferences { totem: true, fill: true, protect_vines: true });
        assert!(s.preferences_ready && s.preferences.totem && s.preferences.fill && !s.preferences.protect_vines);
        s.saved_preference(&path, "auto_totem", false);
        assert!(s.preferences_ready && !s.preferences.totem && s.preferences.fill && !s.preferences.protect_vines);
        s.invalidate_preferences();
        s.accept_preferences(&path, 0, Preferences { totem: true, fill: true, protect_vines: true });
        assert!(!s.preferences_ready && !s.preferences.totem && !s.preferences.fill && !s.preferences.protect_vines);
        s.accept_preferences(Path::new("instance-b"), s.revision, Preferences { totem: true, fill: true, protect_vines: true });
        assert!(!s.preferences_ready);
        s.accept_preferences(&path, s.revision, Preferences::default());
        assert!(s.preferences_ready && !s.preferences.totem && !s.preferences.fill);
    }

    #[test]
    fn owner_changes_and_disabled_frames_forget_all_inventory_observations() {
        let old = owner(1, 2, 3);
        for next in [None, Some(owner(4, 2, 3)), Some(owner(1, 5, 3)), Some(owner(1, 2, 6))] {
            let mut s = State::default();
            s.observe(Some(old));
            s.watch.seen[0] = stack("minecraft:bread", 1);
            s.watch.ran_out[1] = Some(("minecraft:stone".into(), Instant::now()));
            s.watch.last_swap = Some(Instant::now());
            s.observe(next);
            assert!(s.watch.seen.iter().all(Option::is_none));
            assert!(s.watch.ran_out.iter().all(Option::is_none));
            assert!(s.watch.last_swap.is_none());
        }
    }

    #[test]
    fn last_item_only_and_same_item_in_inventory() {
        let at = Instant::now();
        let mut watch = Watch::default();
        let mut items = empty();
        items[2] = stack("minecraft:bread", 1);
        items[3] = stack("minecraft:stone", 12);
        items[19] = stack("minecraft:bread", 20);
        let prefs = Preferences { fill: true, ..Preferences::default() };
        assert_eq!(watch.plan(&items, prefs, at), None);
        items[2] = None;
        items[3] = None;
        assert_eq!(watch.plan(&items, prefs, at), Some((19, SwapWith::Hotbar(2))));
        items[2] = stack("minecraft:apple", 3);
        assert_eq!(watch.plan(&items, prefs, at), None);
    }

    #[test]
    fn totem_priority_rate_limit_and_expiry() {
        let at = Instant::now();
        let mut watch = Watch::default();
        let mut items = empty();
        items[0] = stack("minecraft:bread", 1);
        items[18] = stack("minecraft:bread", 4);
        items[20] = stack(TOTEM, 1);
        let prefs = Preferences { totem: true, fill: true, ..Preferences::default() };
        assert_eq!(totem_slot(&items, false, prefs.totem), None);
        assert_eq!(watch.plan(&items, prefs, at), None);
        items[0] = None;
        assert_eq!(totem_slot(&items, true, prefs.totem), Some(20));
        watch.last_swap = Some(at);
        assert!(!watch.ready(at));
        assert_eq!(watch.plan(&items, prefs, at), None);
        assert_eq!(watch.plan(&items, prefs, at + SWAP_GAP - Duration::from_millis(1)), None);
        assert_eq!(watch.plan(&items, prefs, at + SWAP_GAP), Some((18, SwapWith::Hotbar(0))));
        assert_eq!(watch.plan(&items, prefs, at + REFILL_FOR + Duration::from_millis(1)), None);
    }

    #[test]
    fn off_switch_forgets_pending_refill_and_reads_are_bounded() {
        let at = Instant::now();
        let mut watch = Watch::default();
        let mut items = empty();
        items[0] = stack("minecraft:bread", 1);
        items[10] = stack("minecraft:bread", 20);
        let prefs = Preferences { fill: true, ..Preferences::default() };
        watch.plan(&items, prefs, at);
        items[0] = None;
        watch.plan(&items, Preferences::default(), at);
        assert_eq!(watch.plan(&items, prefs, at), None);
        assert!(enabled("true\n".as_bytes()));
        for raw in ["false".into(), "yes".into(), "true".to_owned() + &" ".repeat(65)] {
            assert!(!enabled(raw.as_bytes()));
        }
        assert_eq!((menu_slot(0), menu_slot(8), menu_slot(9), menu_slot(35)), (36, 44, 9, 35));
    }

    #[test]
    fn first_totem_move_is_not_a_last_item_observation_and_failure_keeps_refill_available() {
        let at = Instant::now();
        let mut items = empty();
        items[2] = stack(TOTEM, 1);
        items[18] = stack(TOTEM, 5);
        let prefs = Preferences { totem: true, fill: true, ..Preferences::default() };
        let mut watch = Watch::default();
        assert_eq!(totem_slot(&items, true, prefs.totem), Some(2));
        // The successful ordinary prediction has moved slot 2 before refill observes it.
        items[2] = None;
        watch.last_swap = Some(at);
        assert_eq!(watch.plan(&items, prefs, at), None);
        assert_eq!(watch.plan(&items, prefs, at + SWAP_GAP), None);
        // A refused totem click does not consume the swap budget or block a valid refill.
        watch.last_swap = None;
        items[0] = stack("minecraft:bread", 1);
        items[20] = stack("minecraft:bread", 10);
        watch.plan(&items, prefs, at);
        items[0] = None;
        assert!(watch.ready(at));
        assert_eq!(watch.plan(&items, prefs, at), Some((20, SwapWith::Hotbar(0))));
    }
}
