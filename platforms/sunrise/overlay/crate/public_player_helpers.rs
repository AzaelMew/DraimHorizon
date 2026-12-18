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
    unsynced_tool: Option<Owner>,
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
        tools: yes("auto_tools") && yes("experiments_accepted"), holding: yes("auto_tools_only_holding_tool"),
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
    ItemResource::of(stack).value(host, &mod_api::ComponentId::new(name)?)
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
trait Mapping {
    fn down(&self) -> Option<bool>;
    fn write(&mut self, down: bool) -> bool;
}
fn set_mapping(mapping: &mut impl Mapping, down: bool) -> bool {
    let Some(current) = mapping.down() else { return false; };
    if current == down { return true; }
    if !mapping.write(down) { return false; }
    // Toggle mappings ignore false. Flip once only when the read proves it stayed on.
    if !down && mapping.down() == Some(true) && !mapping.write(true) { return false; }
    mapping.down() == Some(down)
}
fn use_down(host: &mut dyn ClientHost, down: bool) -> bool {
    button_down(host, true, down)
}
pub fn button_down(host: &mut dyn ClientHost, right: bool, down: bool) -> bool {
    struct Use<'a> { key: mod_api::VanillaKeyMappingRef, host: &'a mut dyn ClientHost }
    impl Mapping for Use<'_> {
        fn down(&self) -> Option<bool> { self.key.is_down(self.host).ok() }
        fn write(&mut self, down: bool) -> bool { self.key.set_down(self.host, down).is_ok() }
    }
    let Ok(key) = host.vanilla_key_mapping(if right { "key.use" } else { "key.attack" }) else { return false; };
    set_mapping(&mut Use { key, host }, down)
}
pub fn cancel(host: &mut dyn ClientHost) {
    let (own, meal, held) = state(|s| (s.owner, s.meal.take(), std::mem::take(&mut s.use_owned)));
    let same_player = own.is_some_and(|own| host.local_player().is_some_and(|p|
        p.uuid() == own.uuid && p.entity().epoch().get() == own.epoch));
    if same_player {
        if held && !physical(host, "key.use") { let _ = use_down(host, false); }
        if let Some(meal) = meal {
            let selected = host.local_player().and_then(|p| p.selected_slot(host));
            if selected == Some(meal.model.slot) { let _ = host.select_hotbar_slot(meal.model.original as u8); }
        }
    }
}
pub fn busy() -> bool { state(|s| s.meal.is_some()) }
pub fn frame(host: &mut dyn ClientHost) {
    if !playing(host) || physical(host, "key.attack") || physical(host, "key.use") {
        cancel(host);
    }
}
pub fn manual_press(host: &mut dyn ClientHost, mapping: &str) {
    if mapping != "key.attack" && mapping != "key.use" && !mapping.starts_with("key.hotbar.") { return; }
    let (held, own) = state(|s| (s.use_owned, s.owner));
    let release = mapping == "key.use" && held && own.is_some_and(|own|
        host.local_player().is_some_and(|p| p.uuid() == own.uuid && p.entity().epoch().get() == own.epoch));
    cancel(host);
    // The physical press has not reached the logical mapping yet. Clear our
    // hold first so the game's toggle handler applies this new press once.
    if release { let _ = use_down(host, false); }
}

pub fn command(host: &mut dyn ClientHost, invocation: &mod_api::CommandInvocation) -> Option<i32> {
    let args = invocation.arguments.iter().find_map(|arg| match &arg.value {
        mod_api::CommandArgumentValue::String(value) if arg.name == "args" => Some(value.as_str()),
        _ => None,
    }).unwrap_or("");
    let language = crate::public_chat::settings(host).language;
    let result = configure(host, args);
    let text = match result {
        Ok(()) => language.text("Настройка помощников сохранена.", "Helper preference saved.").to_owned(),
        Err(error) => error,
    };
    let _ = host.chat_line(mod_api::Text::literal(text));
    Some(1)
}

fn configure(host: &mut dyn ClientHost, args: &str) -> Result<(), String> {
    use std::io::Write;
    let l = crate::public_chat::settings(host).language;
    let words: Vec<_> = args.split_whitespace().collect();
    let flags = [
        ("eat", "auto_eat"), ("heal", "auto_eat_to_heal"), ("tools", "auto_tools"),
        ("holding", "auto_tools_only_holding_tool"), ("inventory", "auto_tools_from_inventory"),
    ];
    let (key, value) = match words.as_slice() {
        ["accept"] => ("experiments_accepted", "true".to_owned()),
        [name, value] if matches!(*value, "on" | "off") => {
            let key = flags.iter().find(|(name_, _)| name_ == name).map(|(_, key)| *key)
                .ok_or_else(|| l.text("Неизвестный помощник.", "Unknown helper.").to_owned())?;
            (key, (*value == "on").to_string())
        }
        ["food", action] if matches!(*action, "add" | "remove" | "clear") => {
            let current = path(host).join("auto_eat_foods");
            if std::fs::metadata(&current).is_ok_and(|m| m.len() > 16384) {
                return Err(l.text("Список еды слишком велик; файл сохранён без изменений.", "Food list is too large; its file was preserved.").into());
            }
            let raw = match std::fs::read_to_string(&current) {
                Ok(raw) if raw.len() <= 16384 && serde_json::from_str::<Vec<String>>(&raw).is_ok() => raw,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => "[]".into(),
                _ => return Err(l.text("Список еды повреждён; файл сохранён без изменений.", "Food list is invalid; its file was preserved.").into()),
            };
            let mut foods = eat::allowed_foods(Some(&raw));
            if *action == "clear" { foods.clear(); } else {
                let player = host.local_player().ok_or("No player")?;
                let selected = player.selected_slot(host).ok_or("No inventory")?;
                let own = owner(host).ok_or("Close the container first")?;
                let stacks = items(host, own).ok_or("No inventory")?;
                let stack = stacks.get(selected).and_then(Option::as_ref).ok_or("Hold the food in your main hand")?;
                let item = stack.item().id(host).ok_or("Unknown item")?;
                if *action == "remove" { foods.retain(|f| f != item); }
                else {
                    if eat::avoid(item) || nutrition(host, stack).is_none() {
                        return Err(l.text("Этот предмет не подходит для автоеды.", "This item is unsuitable for Auto Eat.").into());
                    }
                    if !foods.iter().any(|f| f == item) && foods.len() < 256 { foods.push(item.to_owned()); }
                }
            }
            ("auto_eat_foods", serde_json::to_string(&foods).map_err(|e| e.to_string())?)
        }
        _ => return Err(l.text(
            "/horizonhelpers eat|heal|tools|holding|inventory on|off; food add|remove|clear. Держите еду в руке. Помощники управляют предметами и вводом; для согласия введите /horizonhelpers accept.",
            "/horizonhelpers eat|heal|tools|holding|inventory on|off; food add|remove|clear. Hold the food in your main hand. Helpers control items and input; consent with /horizonhelpers accept."
        ).into()),
    };
    let dir = path(host);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let target = dir.join(key);
    if key != "auto_eat_foods" && target.exists() {
        let raw = std::fs::read_to_string(&target).map_err(|e| e.to_string())?;
        if !matches!(raw.trim(), "true" | "false") {
            return Err(l.text("Настройка повреждена; файл сохранён без изменений.", "Preference is invalid; its file was preserved.").into());
        }
    }
    let pending = target.with_extension(format!("{}.pending", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&pending).map_err(|e| e.to_string())?;
    let result = (|| {
        file.write_all(value.as_bytes())?; file.sync_all()?; drop(file);
        std::fs::rename(&pending, &target)
    })();
    if result.is_err() { let _ = std::fs::remove_file(pending); }
    result.map_err(|e| e.to_string())?;
    cancel(host);
    state(|s| { s.ready = false; s.checked = None; s.worker = None; });
    Ok(())
}
fn swap(host: &mut dyn ClientHost, own: Owner, before: &[Option<ItemStack>], slot: usize, selected: usize, gap: u64) {
    if !(9..36).contains(&slot) || selected >= 9 { return; }
    if !state(|s| s.swapped.is_none_or(|t| t.elapsed().as_millis() >= u128::from(gap))) { return; }
    let spare = (0..9).filter(|i| *i != selected).find(|i| before[*i].is_none())
        .or_else(|| (0..9).rev().find(|i| *i != selected));
    if let Some(spare) = spare && owner(host) == Some(own)
        && host.local_player().and_then(|p| p.selected_slot(host)) == Some(selected)
        && items(host, own).as_deref() == Some(before)
        && own.menu.click(host, &[MenuClick::Swap { slot, with: SwapWith::Hotbar(spare as u8) }]) {
        state(|s| s.swapped = Some(Instant::now()));
    }
}
pub fn tick(host: &mut dyn ClientHost) {
    state(|s| s.unsynced_tool = None);
    poll(host);
    let actual = owner(host);
    if state(|s| s.owner != actual) { cancel(host); state(|s| { s.owner = actual; s.swapped = None; }); }
    if !playing(host) || physical(host, "key.attack") || physical(host, "key.use") {
        cancel(host); return;
    }
    let Some(own) = actual else { return; };
    let Some(prefs) = state(|s| s.ready.then(|| s.prefs.clone())) else { cancel(host); return; };
    let Some(player) = host.local_player() else { return; };
    let (Some(level), Some(selected), Some(stacks)) = (player.food(host), player.selected_slot(host), items(host, own)) else { return; };
    let heal = prefs.heal && host.living(player.entity()).is_some_and(|body| {
        body.health(host).zip(body.max_health(host)).is_some_and(|(h, max)| eat::injured(h, f64::from(max)))
    });
    let food = |slot: usize| {
        let stack = stacks.get(slot)?.as_ref()?;
        let id = stack.item().id(host)?;
        (stack.count() > 0 && eat::allowed(id, &prefs.foods)).then(|| eat::Food {
            slot, item: id.to_owned(), nutrition: nutrition(host, stack).unwrap_or(0),
        }).filter(|f| eat::eligible(f.nutrition, level.level, heal))
    };
    let mut meal = state(|s| s.meal.take());
    if let Some(m) = &mut meal {
        if selected != m.model.slot { state(|s| s.meal = meal); cancel(host); return; }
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
        if owner(host) == Some(own) && items(host, own).as_ref() == Some(&stacks)
            && host.select_hotbar_slot(food.slot as u8).is_ok() {
            state(|s| s.meal = Some(Meal { model: eat::Meal::new(selected, food, level.level, 0), since: Instant::now() }));
        }
    }
}

fn wait_for_carried_slot(
    unsynced: Option<Owner>,
    current: Option<Owner>,
    prediction: mod_api::ClientMiningPrediction,
) -> bool {
    prediction.starting && current.is_some() && current == unsynced
}

pub fn mining_predict(host: &dyn ClientHost, event: &mut mod_api::ClientMiningPredictEvent) -> mod_api::Flow {
    let current = owner(host);
    if wait_for_carried_slot(state(|s| s.unsynced_tool), current, event.prediction) {
        mod_api::Flow::Cancel
    } else {
        mod_api::Flow::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Button { down: bool, toggle: bool, writes: Vec<bool>, fail: bool }
    impl Mapping for Button {
        fn down(&self) -> Option<bool> { Some(self.down) }
        fn write(&mut self, value: bool) -> bool {
            self.writes.push(value);
            if self.fail { return false; }
            if self.toggle { if value { self.down = !self.down; } }
            else { self.down = value; }
            true
        }
    }
    #[test]
    fn holding_and_toggle_use_both_start_once_and_release() {
        for toggle in [false, true] {
            let mut button = Button { down: false, toggle, writes: Vec::new(), fail: false };
            for _ in 0..8 { assert!(set_mapping(&mut button, true)); }
            assert_eq!(button.writes, [true]);
            assert!(set_mapping(&mut button, false));
            assert!(!button.down);
            let writes = button.writes.len();
            assert!(set_mapping(&mut button, false));
            assert_eq!(writes, button.writes.len());
        }
    }
    #[test]
    fn refused_mapping_never_reports_owned_input() {
        let mut button = Button { down: false, toggle: false, writes: Vec::new(), fail: true };
        assert!(!set_mapping(&mut button, true));
        assert!(!button.down);
    }

    #[test]
    fn a_late_slot_switch_defers_normal_and_instant_break_starts() {
        let player = mod_api::__private::game::player_ref(
            mod_api::EntityRef::new(mod_api::WorldEpoch::new(1), 1), 1,
        );
        let owner = Owner {
            uuid: 1,
            epoch: 1,
            menu: mod_api::__private::game::menu_ref(player, 0, 1),
        };
        for progress in [0.2, 1.0] {
            let prediction = mod_api::ClientMiningPrediction {
                pos: [1, 2, 3], face: [0, 1, 0], starting: true, progress,
            };
            assert!(wait_for_carried_slot(Some(owner), Some(owner), prediction));
            assert!(!wait_for_carried_slot(None, Some(owner), prediction));
            assert!(!wait_for_carried_slot(Some(owner), Some(Owner { epoch: 2, ..owner }), prediction));
            assert!(!wait_for_carried_slot(Some(owner), Some(owner), mod_api::ClientMiningPrediction {
                starting: false, ..prediction
            }));
        }
    }
}

pub fn pick(host: &mut dyn ClientHost, event: &mod_api::ClientPickEvent<'_>) {
    use mod_api::HostBlockStates as _;
    if !playing(host) || busy() || !logical(host, "key.attack") || logical(host, "key.use") { return; }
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
    let Some(slot) = crate::auto_tools::rank_slot(
        selected, crate::auto_tools::search_slots(prefs.inventory),
        |slot| candidates.iter().any(|(i, _)| *i == slot),
        |slot| candidates.iter().any(|(i, fresh)| *i == slot && *fresh),
    ) else { return; };
    if slot < 9 {
        if slot != selected
            && owner(host) == Some(own)
            && items(host, own).as_ref() == Some(&stacks)
            && host.local_player().and_then(|p| p.selected_slot(host)) == Some(selected)
            && host.select_hotbar_slot(slot as u8).is_ok()
        {
            state(|s| s.unsynced_tool = Some(own));
        }
    } else {
        swap(host, own, &stacks, slot, selected, 250);
    }
}
