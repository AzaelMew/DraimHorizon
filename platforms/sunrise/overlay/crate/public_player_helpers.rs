//! Manual-play helpers using public inventory, selection and mapping operations.
use crate::auto_eat as eat;
use mod_api::{ClientHost, CrosshairTarget, ItemResource, ItemStack, MenuClick, MenuRef, SwapWith, Tag};
use std::{io::Read, path::PathBuf, sync::{Mutex, mpsc}, time::Instant};

const ID: &str = "draimhorizon";
#[derive(Clone, Default)]
struct Preferences {
    eat: bool, heal: bool, foods: Vec<String>,
    tools: bool, holding: bool, inventory: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner { uuid: u128, epoch: u64, menu: MenuRef }
struct Meal { model: eat::Meal, since: Instant }
#[derive(Default)]
struct State {
    owner: Option<Owner>, meal: Option<Meal>, use_owned: bool,
    path: Option<PathBuf>, prefs: Preferences, ready: bool,
    worker: Option<mpsc::Receiver<(PathBuf, Preferences)>>,
    checked: Option<Instant>, swapped: Option<Instant>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}
fn path(host: &dyn ClientHost) -> PathBuf {
    crate::data_storage::settings_data_dir(|| host.instance_dir().join("sunrise-mods/.sunrise-mod-data/draimhorizon"))
}
fn read(path: &std::path::Path) -> Preferences {
    let raw = |key| {
        let mut text = String::new();
        std::fs::File::open(path.join(key)).ok()?.take(16385).read_to_string(&mut text).ok()?;
        (text.len() <= 16384).then_some(text)
    };
    let yes = |key| raw(key).is_some_and(|s| s.trim() == "true");
    Preferences {
        eat: eat::active(raw("auto_eat").as_deref().map(str::trim), raw("experiments_accepted").as_deref().map(str::trim)),
        heal: yes("auto_eat_to_heal"),
        foods: eat::allowed_foods(raw("auto_eat_foods").as_deref()),
        tools: yes("auto_tools"), holding: yes("auto_tools_only_holding_tool"),
        inventory: yes("auto_tools_from_inventory"),
    }
}
fn poll(host: &dyn ClientHost) {
    let current = path(host);
    state(|s| {
        if s.path.as_ref() != Some(&current) {
            s.path = Some(current.clone()); s.ready = false; s.checked = None;
        }
        if let Some(worker) = &s.worker {
            match worker.try_recv() {
                Ok((path, prefs)) => {
                    if s.path.as_ref() == Some(&path) { s.prefs = prefs; s.ready = true; }
                    s.worker = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => s.worker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if s.worker.is_some() || s.checked.is_some_and(|t| t.elapsed().as_secs() < 2) { return; }
        let (tx, rx) = mpsc::sync_channel(1);
        if std::thread::Builder::new().name("draimhorizon-input-settings".into())
            .spawn(move || { let prefs = read(&current); let _ = tx.send((current, prefs)); }).is_ok() {
            s.worker = Some(rx);
        }
        s.checked = Some(Instant::now());
    });
}
fn owner(host: &dyn ClientHost) -> Option<Owner> {
    let p = host.local_player()?;
    let menu = p.container_menu(host)?;
    (menu.kind(host) == Some(None) && menu.slot_count(host) == Some(46))
        .then_some(Owner { uuid: p.uuid(), epoch: p.entity().epoch().get(), menu })
}
fn playing(host: &dyn ClientHost) -> bool {
    host.on(ID) && host.playing() && host.window_focused() && host.is_mouse_grabbed()
        && !host.is_paused() && !host.reload_overlay_visible()
        && host.mod_screen().is_none() && host.observed_screen_id().is_none()
}
fn items(host: &dyn ClientHost, own: Owner) -> Option<Vec<Option<ItemStack>>> {
    (0..36).map(|i| own.menu.slot(host, if i < 9 { i + 36 } else { i })).collect()
}
fn component(host: &dyn ClientHost, stack: &ItemStack, name: &str) -> Option<Tag> {
    ItemResource::of(stack).value(host, &mod_api::ComponentId::new(name).ok()?)
}
fn number(host: &dyn ClientHost, stack: &ItemStack, name: &str) -> u32 {
    match component(host, stack, name) { Some(Tag::Int(n)) => n.max(0) as u32, _ => 0 }
}
fn nutrition(host: &dyn ClientHost, stack: &ItemStack) -> Option<i32> {
    let Tag::Compound(food) = component(host, stack, "minecraft:food")? else { return None; };
    match food.get(&mod_api::JavaString::from("nutrition")) {
        Some(Tag::Int(n)) if *n > 0 => Some(*n), _ => None,
    }
}
fn physical(host: &dyn ClientHost, name: &str) -> bool {
    host.vanilla_key_mapping(name).ok().and_then(|k| k.physical_down(host).ok()).unwrap_or(true)
}
fn logical(host: &dyn ClientHost, name: &str) -> bool {
    host.vanilla_key_mapping(name).ok().and_then(|k| k.is_down(host).ok()).unwrap_or(true)
}
fn use_down(host: &mut dyn ClientHost, down: bool) -> bool {
    let Ok(key) = host.vanilla_key_mapping("key.use") else { return false; };
    if key.is_down(host).ok() == Some(down) { return true; }
    if key.set_down(host, down).is_err() { return false; }
    // Toggle mappings ignore false. Flip once only when the read proves it stayed on.
    if !down && key.is_down(host).ok() == Some(true) { let _ = key.set_down(host, true); }
    key.is_down(host).ok() == Some(down)
}
pub fn cancel(host: &mut dyn ClientHost) {
    let (own, meal, held) = state(|s| (s.owner, s.meal.take(), std::mem::take(&mut s.use_owned)));
    if own.is_some() && owner(host) == own {
        if held && !physical(host, "key.use") { let _ = use_down(host, false); }
        if let Some(meal) = meal {
            let selected = host.local_player().and_then(|p| p.selected_slot(host));
            if selected == Some(meal.model.slot) { let _ = host.select_hotbar_slot(meal.model.original as u8); }
        }
    }
}
pub fn busy() -> bool { state(|s| s.meal.is_some()) }
fn swap(host: &mut dyn ClientHost, own: Owner, before: &[Option<ItemStack>], slot: usize, selected: usize, gap: u64) {
    if !state(|s| s.swapped.is_none_or(|t| t.elapsed().as_millis() >= u128::from(gap))) { return; }
    let spare = (0..9).filter(|i| *i != selected).find(|i| before[*i].is_none())
        .or_else(|| (0..9).rev().find(|i| *i != selected));
    if let Some(spare) = spare && owner(host) == Some(own)
        && items(host, own).as_deref() == Some(before)
        && own.menu.click(host, &[MenuClick::Swap { slot, with: SwapWith::Hotbar(spare as u8) }]) {
        state(|s| s.swapped = Some(Instant::now()));
    }
}
pub fn tick(host: &mut dyn ClientHost) {
    poll(host);
    let actual = owner(host);
    if state(|s| s.owner != actual) { cancel(host); state(|s| { s.owner = actual; s.swapped = None; }); }
    if !playing(host) || physical(host, "key.attack") || physical(host, "key.use") {
        cancel(host); return;
    }
    let Some(own) = actual else { return; };
    let Some(prefs) = state(|s| s.ready.then(|| s.prefs.clone())) else { return; };
    let Some(player) = host.local_player() else { return; };
    let (Some(level), Some(selected), Some(stacks)) = (player.food(host), player.selected_slot(host), items(host, own)) else { return; };
    let heal = prefs.heal && {
        let body = player.living();
        body.health(host).zip(body.max_health(host)).is_some_and(|(h, max)| eat::injured(h, f64::from(max)))
    };
    let food = |slot: usize| {
        let stack = stacks.get(slot)?.as_ref()?;
        let id = stack.item().id(host)?;
        (stack.count() > 0 && eat::allowed(id, &prefs.foods)).then(|| eat::Food {
            slot, item: id.to_owned(), nutrition: nutrition(host, stack).unwrap_or(0),
        }).filter(|f| eat::eligible(f.nutrition, level.level, heal))
    };
    let mut meal = state(|s| s.meal.take());
    if let Some(m) = &mut meal {
        let usable = food(m.model.slot).is_some_and(|f| f.item == m.model.item);
        let action = m.model.input(selected, level.level, prefs.eat, usable, m.since.elapsed().as_millis() as u64);
        // Put it back before cancellation so restoring the original slot has its owner.
        state(|s| s.meal = meal);
        match action {
            eat::MealInput::Stop { .. } => cancel(host),
            eat::MealInput::Select(slot) => { let _ = host.select_hotbar_slot(slot as u8); }
            eat::MealInput::HoldUse => {
                if use_down(host, true) { state(|s| s.use_owned = true); } else { cancel(host); }
            }
        }
        return;
    }
    if !prefs.eat || logical(host, "key.use") || logical(host, "key.attack") { return; }
    let choices: Vec<_> = (0..36).filter_map(food).collect();
    if let Some(food) = eat::choose_healing(&choices, level.level, heal) {
        if food.slot >= 9 { swap(host, own, &stacks, food.slot, selected, 1000); return; }
        if host.select_hotbar_slot(food.slot as u8).is_ok() {
            state(|s| s.meal = Some(Meal { model: eat::Meal::new(selected, food, level.level, 0), since: Instant::now() }));
        }
    }
}

pub fn pick(host: &mut dyn ClientHost, event: &mod_api::ClientPickEvent<'_>) {
    use mod_api::HostBlockStates as _;
    if !playing(host) || busy() || !physical(host, "key.attack") || logical(host, "key.use") { return; }
    let Some(prefs) = state(|s| s.ready.then(|| s.prefs.clone())) else { return; };
    if !prefs.tools { return; }
    let Some(own) = owner(host) else { return; };
    let Some(player) = host.local_player() else { return; };
    let (Some(selected), Some(stacks)) = (player.selected_slot(host), items(host, own)) else { return; };
    let held = stacks.get(selected).and_then(Option::as_ref).and_then(|s| s.item().id(host));
    if prefs.holding && !held.is_some_and(|id| ["_pickaxe", "_axe", "_shovel"].iter().any(|k| id.ends_with(k))) { return; }
    let Some(CrosshairTarget::Block { pos, .. }) = *event.result else { return; };
    let Some(block) = player.level(host).and_then(|l| l.block_state(host, [pos.x, pos.y, pos.z])) else { return; };
    let states = host.block_states();
    if states.destroy_speed(block).is_none_or(|speed| speed < 0.0) { return; }
    let mut candidates = Vec::new();
    for (slot, stack) in stacks.iter().enumerate().take(if prefs.inventory { 36 } else { 9 }) {
        let Some(stack) = stack else { continue; };
        let Some(id) = stack.item().id(host) else { continue; };
        let max = number(host, stack, "minecraft:max_damage");
        let left = max.saturating_sub(number(host, stack, "minecraft:damage"));
        if stack.count() > 0 && ["_pickaxe", "_axe", "_shovel"].iter().any(|k| id.ends_with(k))
            && (max == 0 || left > (max / 200).max(3))
            && states.is_correct_tool_for_drops(stack, block) == Some(true) {
            candidates.push((slot, max == 0 || u64::from(left) * 5 >= u64::from(max)));
        }
    }
    let order = |fresh| std::iter::once(selected).chain(0..36).find(|slot| {
        candidates.iter().any(|(i, f)| i == slot && (!fresh || *f))
    });
    let Some(slot) = order(true).or_else(|| order(false)) else { return; };
    if slot < 9 { let _ = host.select_hotbar_slot(slot as u8); }
    else { swap(host, own, &stacks, slot, selected, 250); }
}
