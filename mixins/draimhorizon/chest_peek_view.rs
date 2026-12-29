use crate::game::{
    Game,
    claim_borders_chest_peek::*,
    claim_borders_komitools::{Level, Switch},
    claim_borders_komitools_view as komi, claim_borders_shulker_peek as peek,
};
use claim_borders_relay_client::translation::Language;
use horizon_client::{hud::HudBatch, items::ItemStack};
use std::{cell::RefCell, collections::HashMap, time::Instant};
const MEMORY_LIMIT: usize = 4096;
const SCAN_EVERY: u32 = 10;
const ESP_LIMIT: usize = 400;
const ENDER: [i32; 3] = [i32::MIN, i32::MIN, i32::MIN];
struct Seen {
    items: Vec<Option<ItemStack>>,
    at: Instant,
    block: String,
}
#[derive(Default)]
struct State {
    open: Option<(i32, [i32; 3])>,
    memory: HashMap<(String, [i32; 3]), Seen>,
    esp: Vec<([i32; 3], Kind)>,
    ticks: u32,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub(super) fn reset() {
    state(|s| {
        s.open = None;
        s.esp.clear();
        s.ticks = 0;
    });
}
pub(super) fn rescan() {
    state(|s| {
        s.esp.clear();
        s.ticks = 0;
    });
}
fn place(game: &Game<'_>, pos: [i32; 3]) -> Option<(String, [i32; 3])> {
    let address = &game.remote.as_ref()?.session.address;
    Some(if block_name(game, pos) == "minecraft:ender_chest" {
        (address.clone(), ENDER)
    } else {
        (format!("{address}|{}", game.dim.id()), pos)
    })
}
fn block_name(game: &Game<'_>, pos: [i32; 3]) -> String {
    game.res
        .facts()
        .get(game.world.block(pos[0], pos[1], pos[2]))
        .name
        .to_string()
}

pub(crate) fn opened(container: i32, physical: Option<[i32; 3]>) {
    state(|s| s.open = physical.map(|pos| (container, pos)));
}

pub(super) fn tick(game: &Game<'_>) {
    if komi::on(game, Switch::Peek) {
        remember(game);
    }
    if komi::on(game, Switch::Esp) {
        let due = state(|s| {
            s.ticks = s.ticks.wrapping_add(1);
            s.ticks % SCAN_EVERY == 1
        });
        if due {
            let found = scan(game);
            state(|s| s.esp = found);
        }
    }
}
fn remember(game: &Game<'_>) {
    let Some((id, pos)) = state(|s| s.open) else {
        return;
    };
    if game.remote_menu().0 != id {
        state(|s| s.open = None);
        return;
    }
    let Some((scope, key)) = place(game, pos) else {
        return;
    };
    let items: Vec<Option<ItemStack>> = game
        .slots()
        .into_iter()
        .filter(|slot| (300..600).contains(slot))
        .map(|slot| game.slot_view(slot))
        .collect();
    if items.is_empty() {
        return;
    }
    let block = block_name(game, pos);
    state(|s| {
        if s.memory.len() >= MEMORY_LIMIT && !s.memory.contains_key(&(scope.clone(), key)) {
            if let Some(oldest) = s
                .memory
                .iter()
                .min_by_key(|(_, seen)| seen.at)
                .map(|(k, _)| k.clone())
            {
                s.memory.remove(&oldest);
            }
        }
        s.memory.insert(
            (scope, key),
            Seen {
                items,
                at: Instant::now(),
                block,
            },
        );
    });
}
fn scan(game: &Game<'_>) -> Vec<([i32; 3], Kind)> {
    let Some(me) = game.player.as_ref().map(|p| p.position) else {
        return Vec::new();
    };
    let radius = f64::from(komi::level(game, Level::EspRadius));
    let mut found = Vec::new();
    for chunk in chunks_near(me.x, me.z, radius) {
        for &(x, y, z) in game.world.block_entities.in_chunk(chunk) {
            let d = (f64::from(x) + 0.5 - me.x).powi(2)
                + (f64::from(y) + 0.5 - me.y).powi(2)
                + (f64::from(z) + 0.5 - me.z).powi(2);
            if d > radius * radius {
                continue;
            }
            if let Some(kind) = kind(&block_name(game, [x, y, z])) {
                found.push((d, [x, y, z], kind));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.truncate(ESP_LIMIT);
    found
        .into_iter()
        .map(|(_, pos, kind)| (pos, kind))
        .collect()
}

pub(super) fn render(game: &Game<'_>, gizmos: &mut horizon_client::gizmos::Gizmos) {
    if game.title.is_some() || game.ui.hide_gui || !komi::on(game, Switch::Esp) {
        return;
    }
    for (pos, kind) in state(|s| s.esp.clone()) {
        let (lo, hi) = outline(pos, kind);
        for (start, end) in box_edges(lo, hi) {
            gizmos.on_top.push(horizon_client::gizmos::Line {
                start,
                end,
                color: 0xe0000000 | color(kind),
                width: 1.5,
            });
        }
    }
}

fn aimed(game: &Game<'_>) -> Option<[i32; 3]> {
    if let Some(hit) = game.pick() {
        return Some(hit.pos);
    }
    let pos = game.pick_unfiltered()?.pos;
    game.item_frames
        .iter()
        .any(|f| holds_frame(pos, f.pos, f.step()))
        .then_some(pos)
}

pub(super) fn hud(game: &Game<'_>, batch: &mut HudBatch) {
    if game.title.is_some()
        || game.ui.hide_gui
        || game.screen != crate::game::Screen::Playing
        || !komi::on(game, Switch::Peek)
    {
        return;
    }
    let Some(pos) = aimed(game) else {
        return;
    };
    let block = block_name(game, pos);
    if !remembered(&block) {
        return;
    }
    let Some((scope, key)) = place(game, pos) else {
        return;
    };
    let english = crate::game::claim_borders_chat_view::current_language() == Language::English;
    let neighbours = [[1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];
    let found = state(|s| {
        let fits = |k: [i32; 3]| {
            s.memory
                .get(&(scope.clone(), k))
                .filter(|seen| key == ENDER || seen.block == block)
        };
        fits(key)
            .or_else(|| {
                (key != ENDER)
                    .then(|| {
                        neighbours.iter().find_map(|d| {
                            fits([pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]])
                                .filter(|seen| seen.items.len() == 54)
                        })
                    })
                    .flatten()
            })
            .map(|seen| (seen.items.clone(), seen.at.elapsed().as_secs()))
    });
    let title = match &found {
        Some((items, seconds)) => {
            let filled = items.iter().filter(|i| i.is_some()).count();
            if english {
                format!("{filled}/{} slots · {}", items.len(), age(*seconds, true))
            } else {
                format!("{filled}/{} слотов · {}", items.len(), age(*seconds, false))
            }
        }
        None => if english {
            "Not opened yet: open it once"
        } else {
            "Ещё не открывали: откройте один раз"
        }
        .to_owned(),
    };
    let slot = peek::SLOT;
    let items = found.map(|(items, _)| items).unwrap_or_default();
    let rows = items.len().div_ceil(9).min(6);
    let grid_w: f32 = 9.0 * slot;
    let title_w = game.native_text_width(&title);
    let w = grid_w.max(title_w) + 8.0;
    let h = 16.0 + rows as f32 * slot + if rows > 0 { 4.0 } else { 0.0 };
    let x = (batch.width * 0.5 + 14.0)
        .min(batch.width - w - 4.0)
        .max(4.0);
    let y = (batch.height * 0.5 - h * 0.5).max(4.0);
    game.tooltip_box(batch, None, x, y, w, h);
    crate::game::claim_borders_ui_view::text(
        game,
        batch,
        &title,
        [x + 4.0, y + 4.0],
        0xe6edf5,
        false,
    );
    let origin = [x + 4.0, y + 16.0];
    for (i, item) in items.iter().enumerate().take(54) {
        let (sx, sy) = (
            origin[0] + (i % 9) as f32 * slot,
            origin[1] + (i / 9) as f32 * slot,
        );
        game.native_fill(batch, [sx, sy, slot - 1.0, slot - 1.0], 0x40ffffff);
        game.native_fill(
            batch,
            [sx + 1.0, sy + 1.0, slot - 3.0, slot - 3.0],
            0xc0101018,
        );
        if let Some(stack) = item {
            game.draw_item(batch, stack, sx + 1.0, sy + 1.0);
        }
    }
}
