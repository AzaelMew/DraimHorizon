// Manual-play conveniences, independent of any navigation or building task.
use crate::game::{Game, claim_borders as claims};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Default)]
struct InputState {
    scope: Option<String>,
    use_restore: Option<bool>,
    attack_restore: Option<bool>,
}
fn state<T>(f: impl FnOnce(&mut InputState) -> T) -> T {
    static INPUT: OnceLock<Mutex<InputState>> = OnceLock::new();
    f(&mut INPUT
        .get_or_init(|| Mutex::new(InputState::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}
pub(super) fn reset() {
    *MEAL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    state(|s| *s = InputState::default());
}
pub(super) fn input_begin(game: &mut Game<'_>) {
    let current = scope(game);
    if state(|s| s.scope != current) {
        reset();
        state(|s| s.scope = current);
    }
    crate::game::claim_borders_helpers::tick(game);
    crate::game::claim_borders_schematic_view::keys(game);
    if !auto_eat(game) {
        crate::game::claim_borders_helpers::autoclick(game);
    }
}
pub(super) fn input_end(game: &mut Game<'_>) {
    if let Some(physical) = state(|s| s.attack_restore.take()) {
        game.left = physical;
    }
    if let Some(physical) = state(|s| s.use_restore.take()) {
        game.right = physical;
    }
}

enum Tool {
    Ready,
    /// A swap from the inventory is on its way: try again next tick.
    Wait,
    Missing,
}

struct Meal {
    original: usize,
    slot: usize,
    item: String,
    level: i32,
    since: Instant,
    armed: bool,
}

static MEAL: Mutex<Option<Meal>> = Mutex::new(None);

pub(super) fn scope(game: &Game<'_>) -> Option<String> {
    let p = game.native_player()?;
    Some(if let Some(remote) = game.remote.as_ref() {
        format!(
            "{}#{:032x}#{}#{}",
            remote.session.address,
            remote.profile(),
            p.dimension,
            game.pack.render.generation
        )
    } else {
        format!(
            "{}#{}#{}",
            game.world_root.to_string_lossy(),
            p.dimension,
            game.pack.render.generation
        )
    })
}

/// The world the player is in, for what is kept across sessions (farm plots, schematic
/// previews): the server (or the save in single player) and the dimension. Unlike `scope`, no
/// account and no resource generation (which counts up at every resource reload and starts again
/// with the game), so it is the same after a reconnect and after a restart.
pub(super) fn world_key(game: &Game<'_>) -> Option<String> {
    let p = game.native_player()?;
    Some(if let Some(remote) = game.remote.as_ref() {
        format!("{}#{}", remote.session.address, p.dimension)
    } else {
        format!("{}#{}", game.world_root.to_string_lossy(), p.dimension)
    })
}

/// The stack in slot `slot`: 0..9 the hotbar, 9..36 the main inventory.
fn slot_stack<'a>(game: &'a Game<'_>, slot: usize) -> Option<&'a horizon_client::items::ItemStack> {
    if slot < 9 {
        game.stack_in(slot)
    } else {
        game.inventory.get(slot).and_then(Option::as_ref)
    }
}

/// Durability a tool keeps in reserve so that it never breaks: about half a percent of its
/// total (10 on a netherite tool, 7 on a diamond one), at least 3 points.
fn tool_reserve(max: u32) -> u32 {
    (max / 200).max(3)
}

/// (total durability, durability left) of a stack; (0, 0) for something that does not wear.
fn tool_wear(game: &Game<'_>, stack: &horizon_client::items::ItemStack) -> (u32, u32) {
    let mut max = game
        .res
        .items()
        .items
        .get(&stack.item)
        .map_or(0, |i| i.max_damage);
    if let Some(horizon_world::nbt::Tag::Int(value)) = stack
        .extra
        .as_deref()
        .and_then(|e| e.other("minecraft:max_damage"))
    {
        max = (*value).max(0) as u32;
    }
    (max, max.saturating_sub(stack.damage))
}

/// Whether `stack` is a pickaxe, axe or shovel that still has durability to spare and, with a
/// block given, is the right kind for it.
fn tool_usable(
    game: &Game<'_>,
    stack: &horizon_client::items::ItemStack,
    block: Option<&str>,
    pickaxe_only: bool,
) -> bool {
    let kinds: &[&str] = if pickaxe_only {
        &["_pickaxe"]
    } else {
        &["_pickaxe", "_axe", "_shovel"]
    };
    if !kinds.iter().any(|kind| stack.item.ends_with(kind)) {
        return false;
    }
    let (max, left) = tool_wear(game, stack);
    if max > 0 && left <= tool_reserve(max) {
        return false;
    }
    block.is_none_or(|name| game.res.items().correct_for_drops(Some(stack), name))
}

/// [`tool_slot`] over the first `limit` slots only (9 = the hotbar), cut before ranking.
fn tool_slot_in(
    game: &Game<'_>,
    target: Option<[i32; 3]>,
    pickaxe_only: bool,
    limit: usize,
) -> Option<usize> {
    let block = target.map(|at| game.native_block(at));
    let fits = |slot: &usize| {
        slot_stack(game, *slot)
            .is_some_and(|stack| tool_usable(game, stack, block.as_deref(), pickaxe_only))
    };
    let fresh = |slot: &usize| {
        slot_stack(game, *slot).is_some_and(|stack| {
            let (max, left) = tool_wear(game, stack);
            max == 0 || left * 5 >= max
        })
    };
    crate::game::claim_borders_auto_tools::rank_slot(
        game.selected,
        limit,
        |slot| fits(&slot),
        |slot| fresh(&slot),
    )
}

/// Puts the stack of `slot` in hand: a hotbar slot is selected, a stack of the main inventory
/// is swapped into the hotbar first (into an empty slot, else one `keep` does not protect).
fn hold_slot(game: &mut Game<'_>, slot: usize, keep: &dyn Fn(usize) -> bool) -> Tool {
    use horizon_client::menu::Input;
    static LAST_SWAP: Mutex<Option<Instant>> = Mutex::new(None);
    if slot < 9 {
        if game.selected != slot {
            // The slot change has to reach the server before the first hit: the server works
            // out the break time with the item it believes is in hand, and refuses a block the
            // client broke too fast with a better tool.
            game.selected = slot;
            return Tool::Wait;
        }
        return Tool::Ready;
    }
    let mut last = LAST_SWAP.lock().unwrap_or_else(|e| e.into_inner());
    // One inventory swap every five ticks: enough for the server to answer each, without the
    // job standing still for most of a second at every change of tool.
    if !crate::game::claim_borders_auto_tools::swap_due(
        last.map(|t| t.elapsed().as_millis().min(u128::from(u64::MAX)) as u64),
    ) {
        return Tool::Wait;
    }
    let spare = (0..9)
        .filter(|h| *h != game.selected)
        .find(|h| game.stack_in(*h).is_none())
        .or_else(|| (0..9).rev().find(|h| *h != game.selected && !keep(*h)))
        .or_else(|| (0..9).rev().find(|h| *h != game.selected));
    let Some(spare) = spare else {
        return Tool::Missing;
    };
    *last = Some(Instant::now());
    if game.remote_menu_ops(&[(Some(slot), spare as i32, Input::Swap)]) {
        Tool::Wait
    } else {
        Tool::Missing
    }
}

/// The saved "Eat on its own" switch: on unless the player switched it off. This is what the
/// menu shows and what the player can change; it may be on without being active.
pub(super) fn auto_eat_setting(game: &Game<'_>) -> bool {
    crate::game::claim_borders_auto_eat::enabled(
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_eat::ENABLED_KEY,
        )
        .as_deref(),
    )
}

/// Whether Auto Eat may act: the saved switch (on by default) and the experimental warning
/// accepted. Selecting foods ahead of time is allowed; eating, farm food restocking and pending
/// meals all go through this, so a default-on switch cannot eat before consent.
pub(super) fn auto_eat_enabled(game: &Game<'_>) -> bool {
    crate::game::claim_borders_auto_eat::active(
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_eat::ENABLED_KEY,
        )
        .as_deref(),
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_eat::CONSENT_KEY,
        )
        .as_deref(),
    )
}

pub(super) fn auto_tools_only_holding(game: &Game<'_>) -> bool {
    crate::game::claim_borders_auto_tools::only_holding(
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_tools::ONLY_HOLDING_KEY,
        )
        .as_deref(),
    )
}

pub(super) fn auto_tools_from_inventory(game: &Game<'_>) -> bool {
    crate::game::claim_borders_auto_tools::from_inventory(
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_tools::FROM_INVENTORY_KEY,
        )
        .as_deref(),
    )
}

pub(super) fn auto_eat_to_heal(game: &Game<'_>) -> bool {
    crate::game::claim_borders_auto_eat::heal_enabled(
        game.native_setting(
            claims::SETTINGS_ID,
            crate::game::claim_borders_auto_eat::HEAL_KEY,
        )
        .as_deref(),
    )
}

/// Whether eating may overfill the bar right now: "Eat to heal" is on and the living player is
/// below their actual maximum health.
fn healing(game: &mut Game<'_>) -> bool {
    if !auto_eat_to_heal(game) {
        return false;
    }
    game.player.as_mut().is_some_and(|body| {
        let max = body.attribute("minecraft:max_health").unwrap_or(20.0);
        crate::game::claim_borders_auto_eat::injured(body.health.health(), max)
    })
}

pub(super) fn auto_eat_foods(game: &Game<'_>) -> Vec<String> {
    crate::game::claim_borders_auto_eat::allowed_foods(
        game.native_setting(claims::SETTINGS_ID, "auto_eat_foods")
            .as_deref(),
    )
}

/// Use the same stack-aware food resolver as Horizon's actual consumption path, including
/// food overrides and removals. Shared by selection, pending meals and farm supplies.
pub(super) fn stack_nutrition(
    stack: &horizon_client::items::ItemStack,
    default: Option<(u32, f32)>,
) -> Option<i32> {
    horizon_client::item_sync::food(stack, default)
        .and_then(|(nutrition, _)| i32::try_from(nutrition).ok())
        .filter(|nutrition| *nutrition > 0)
}

/// Eats selected food only when every hunger point fits, during tasks or manual play; with
/// "Eat to heal" on and the player injured, a food that overfills the bar is accepted too
/// (never at a full bar). Holds the use button until the bar rises, then takes the old slot back.
fn auto_eat(game: &mut Game<'_>) -> bool {
    use crate::game::claim_borders_auto_eat as eat;
    let level = game.player.as_ref().map(|p| p.health.food.food as i32);
    let allowed = auto_eat_foods(game);
    let heal = healing(game);
    // Eating is not only for tasks: by hand it waits while the attack or the use button is held
    // (a fight, a block being broken, a bow drawn) and gives way if one is pressed during a meal.
    let running = level.is_some()
        && game.native_on(claims::ID)
        && game.native_playing()
        && auto_eat_enabled(game)
        && !(game.left || game.right);
    let mut meal = MEAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(level) = level else {
        *meal = None;
        return false;
    };
    if let Some(m) = meal.as_mut() {
        // Inventory/server updates can replace the stack after selection. Recheck it and
        // the allowlist before holding use so a pending meal cannot consume another item.
        let still_usable = slot_stack(game, m.slot).is_some_and(|stack| {
            stack.count > 0
                && stack.item.as_ref() == m.item
                && eat::allowed(&stack.item, &allowed)
                && game
                    .res
                    .items()
                    .get(&stack.item)
                    .and_then(|item| stack_nutrition(stack, item.food))
                    .is_some_and(|nutrition| eat::eligible(nutrition, level, heal))
        });
        let done = level > m.level
            || level >= 20
            || !running
            || !still_usable
            || (m.armed && game.selected != m.slot)
            || m.since.elapsed() > Duration::from_millis(eat::EAT_TIMEOUT_MS);
        if done {
            if game.selected == m.slot {
                game.selected = m.original;
            }
            *meal = None;
            return false;
        }
        if !m.armed {
            m.armed = game.selected == m.slot;
            game.selected = m.slot;
            return true;
        }
        let physical = game.right;
        state(|s| s.use_restore = Some(physical));
        game.right = true;
        return true;
    }
    if !running || !eat::hungry(level, true) {
        return false;
    }
    let foods: Vec<eat::Food> = (0..36)
        .filter_map(|slot| {
            let stack = slot_stack(game, slot)?;
            if stack.count == 0 || !eat::allowed(&stack.item, &allowed) {
                return None;
            }
            let nutrition = stack_nutrition(stack, game.res.items().get(&stack.item)?.food)?;
            Some(eat::Food {
                slot,
                item: stack.item.to_string(),
                nutrition,
            })
        })
        .collect();
    let Some(food) = eat::choose_healing(&foods, level, heal).cloned() else {
        return false;
    };
    if food.slot >= 9 {
        // Bring it into the hotbar first (one swap, rate limited), eat it next tick.
        static LAST_SWAP: Mutex<Option<Instant>> = Mutex::new(None);
        let mut last = LAST_SWAP.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none_or(|t| t.elapsed() >= Duration::from_millis(1000)) {
            let spare = (0..9)
                .filter(|h| *h != game.selected)
                .find(|h| game.stack_in(*h).is_none())
                .or_else(|| (0..9).rev().find(|h| *h != game.selected));
            if let Some(spare) = spare {
                *last = Some(Instant::now());
                game.remote_menu_ops(&[(
                    Some(food.slot),
                    spare as i32,
                    horizon_client::menu::Input::Swap,
                )]);
            }
        }
        return false;
    }
    *meal = Some(Meal {
        original: game.selected,
        slot: food.slot,
        item: food.item,
        level,
        since: Instant::now(),
        armed: false,
    });
    game.selected = food.slot;
    true
}

/// Auto Tools: while the attack button is held by hand and no task runs, the hotbar tool that
/// fits the block under the crosshair is selected (the held one stays if it fits). With the
/// held-tool trigger on, it only acts while the main hand holds a pickaxe, axe or shovel. It
/// searches the hotbar only, unless "Allow from inventory" is on.
pub(super) fn auto_tool(game: &mut Game<'_>) {
    if !game.left || game.right || !game.native_playing() {
        return;
    }
    if !crate::game::claim_borders_auto_tools::may_switch(
        auto_tools_only_holding(game),
        slot_stack(game, game.selected).map(|stack| (&*stack.item, stack.count > 0)),
    ) {
        return;
    }
    let Some(at) = game.pick().map(|hit| hit.pos) else {
        return;
    };
    if game
        .res
        .facts()
        .get(game.world.block(at[0], at[1], at[2]))
        .hardness
        < 0.0
    {
        return;
    }
    // The search domain is cut before ranking: the hotbar, or with "Allow from inventory" the
    // main inventory too, whose tool is swapped into the hotbar by the usual rate-limited,
    // locally predicted swap (never a selected index outside the hotbar).
    let limit =
        crate::game::claim_borders_auto_tools::search_slots(auto_tools_from_inventory(game));
    if let Some(slot) = tool_slot_in(game, Some(at), false, limit) {
        hold_slot(game, slot, &|_| false);
    }
}

/// Holds a mouse button for this tick, on top of what the player holds; the player's own state
/// is put back when the input has been handled.
pub(super) fn press_for_click(game: &mut Game<'_>, right: bool) {
    if right {
        let physical = game.right;
        state(|s| {
            s.use_restore.get_or_insert(physical);
        });
        game.right = true;
    } else {
        let physical = game.left;
        state(|s| {
            s.attack_restore.get_or_insert(physical);
        });
        game.left = true;
    }
}
