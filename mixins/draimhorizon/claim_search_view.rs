use crate::game::{
    Game,
    claim_borders_claim_search::{self as model, Area},
    claim_borders_client as client, claim_borders_map as map, claim_borders_map_view as terrain,
    claim_borders_seed_map::contains,
    claim_borders_ui_view as ui,
};
use claim_borders_relay_client::translation::Language;
use horizon_client::hud::HudBatch;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
const REFRESH: Duration = Duration::from_secs(1);
const ROW: f32 = 24.0;
const MAX_QUERY: usize = 32;
struct State {
    open: bool,
    focus: bool,
    query: String,
    areas: Vec<Area>,
    refreshed: Option<Instant>,
    offset: usize,
    next: usize,
    selected: Option<(String, bool)>,
}
static STATE: Mutex<State> = Mutex::new(State {
    open: false,
    focus: false,
    query: String::new(),
    areas: Vec::new(),
    refreshed: None,
    offset: 0,
    next: 0,
    selected: None,
});
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}
fn language() -> Language {
    crate::game::claim_borders_chat_view::current_language()
}
fn panel(size: [f32; 2]) -> [f32; 4] {
    let width = (size[0] - 16.0).min(230.0);
    [
        size[0] - width - 8.0,
        34.0,
        width,
        (size[1] - 72.0).max(60.0),
    ]
}
fn field([x, y, w, _]: [f32; 4]) -> [f32; 4] {
    [x + 6.0, y + 5.0, w - 36.0, 20.0]
}
fn close_button([x, y, w, _]: [f32; 4]) -> [f32; 4] {
    [x + w - 26.0, y + 5.0, 20.0, 20.0]
}
fn row([x, y, w, _]: [f32; 4], slot: usize) -> [f32; 4] {
    [x + 6.0, y + 42.0 + slot as f32 * ROW, w - 12.0, ROW - 2.0]
}
fn rows(panel: [f32; 4]) -> usize {
    ((panel[3] - 46.0) / ROW).max(0.0) as usize
}
pub(super) fn is_open() -> bool {
    state(|s| s.open)
}
pub(super) fn reset() {
    state(|s| {
        s.open = false;
        s.focus = false;
        s.query.clear();
        s.areas.clear();
        s.refreshed = None;
        s.offset = 0;
        s.next = 0;
        s.selected = None;
    });
}
pub(super) fn toggle() -> bool {
    if is_open() {
        reset();
        return false;
    }
    state(|s| {
        s.open = true;
        s.focus = true;
        s.refreshed = None;
    });
    true
}
fn edited(s: &mut State) {
    s.refreshed = None;
    s.offset = 0;
    s.next = 0;
}
fn choose(s: &mut State, index: usize) -> Option<Area> {
    let area = s.areas.get(index)?.clone();
    s.next = index + 1;
    s.selected = Some((area.owner.clone(), area.own));
    Some(area)
}
pub(super) fn character(c: char) -> bool {
    state(|s| {
        if !s.open || !s.focus {
            return false;
        }
        if !c.is_control() && s.query.chars().count() < MAX_QUERY {
            s.query.push(c);
            edited(s);
        }
        true
    })
}
pub(super) fn key(key: &str) -> Option<Option<Area>> {
    let (open, focus) = state(|s| (s.open, s.focus));
    if !open {
        return None;
    }
    if key == "key.keyboard.escape" {
        reset();
        return Some(None);
    }
    if !focus {
        return None;
    }
    Some(state(|s| match key {
        "key.keyboard.enter" | "key.keyboard.keypad.enter" => {
            let index = if s.next < s.areas.len() { s.next } else { 0 };
            choose(s, index)
        }
        "key.keyboard.backspace" => {
            s.query.pop();
            edited(s);
            None
        }
        _ => None,
    }))
}
pub(super) fn mouse(
    size: [f32; 2],
    mouse: [f32; 2],
    button: i32,
    pressed: bool,
) -> Option<Option<Area>> {
    if !pressed || !is_open() {
        return None;
    }
    let panel = panel(size);
    if !contains(panel, mouse) {
        state(|s| s.focus = false);
        return None;
    }
    if button != 0 {
        return Some(None);
    }
    if contains(close_button(panel), mouse) {
        reset();
        return Some(None);
    }
    Some(state(|s| {
        s.focus = contains(field(panel), mouse);
        let slot = (0..rows(panel)).find(|slot| contains(row(panel, *slot), mouse))?;
        let area = choose(s, s.offset + slot)?;
        if size[0] < 520.0 {
            s.open = false;
        }
        Some(area)
    }))
}
pub(super) fn scroll(size: [f32; 2], mouse: [f32; 2], amount: f64) -> bool {
    let panel = panel(size);
    if !is_open() || !contains(panel, mouse) {
        return false;
    }
    if amount.is_finite() && amount != 0.0 {
        state(|s| {
            let last = s.areas.len().saturating_sub(rows(panel));
            s.offset = s
                .offset
                .saturating_add_signed(if amount > 0.0 { -1 } else { 1 })
                .min(last);
        });
    }
    true
}
pub(super) fn highlight(
    game: &Game<'_>,
    batch: &mut HudBatch,
    source: &map::Snapshot,
    dimension: &str,
    view: map::View,
    rect: [f32; 4],
) {
    let Some((owner, own)) = state(|s| s.selected.clone()) else {
        return;
    };
    let (shown, p) = model::highlight(source, &owner, own);
    for overlay in map::overlay_rects(view, dimension, &shown, p, rect) {
        game.native_fill(batch, overlay.rect, overlay.color);
    }
}
pub(super) fn render(
    game: &Game<'_>,
    batch: &mut HudBatch,
    size: [f32; 2],
    source: &map::Snapshot,
    mouse: [f32; 2],
) {
    if !is_open() {
        return;
    }
    let l = language();
    let panel = panel(size);
    let per = rows(panel);
    let own_name = client::own_name();
    let you = l.text("Вы", "You");
    let (query, focus, total, offset, areas, selected) = state(|s| {
        if s.refreshed.is_none_or(|at| at.elapsed() >= REFRESH) {
            let names: Vec<&str> = std::iter::once(you).chain(own_name.as_deref()).collect();
            s.areas = model::find(
                &source.cells,
                &s.query,
                &names,
                &source.dimension,
                source.player,
            );
            s.refreshed = Some(Instant::now());
        }
        s.offset = s.offset.min(s.areas.len().saturating_sub(per));
        (
            s.query.clone(),
            s.focus,
            s.areas.len(),
            s.offset,
            s.areas
                .iter()
                .skip(s.offset)
                .take(per)
                .cloned()
                .collect::<Vec<_>>(),
            s.selected.clone(),
        )
    });
    ui::fill(game, batch, panel, 0xf21a2330);
    let input = field(panel);
    let caption = l.text("Поиск приватов игрока", "Search a player's claims");
    ui::button_base(game, batch, input, caption, focus, mouse);
    ui::icon(
        game,
        batch,
        ui::Icon::Search,
        [input[0] + 4.0, input[1] + 4.0, 12.0, 12.0],
        0x99aebf,
    );
    let shown = match (query.is_empty(), focus) {
        (true, false) => l.text("Имя игрока…", "Player name…").to_owned(),
        (_, true) => format!("{query}│"),
        (false, false) => query.clone(),
    };
    ui::text(
        game,
        batch,
        &ui::clip(game, &shown, input[2] - 24.0),
        [input[0] + 20.0, input[1] + 6.0],
        0xc7d7df,
        false,
    );
    terrain::tool(
        game,
        batch,
        close_button(panel),
        l.text("Закрыть поиск", "Close search"),
        ui::Icon::Close,
        false,
        mouse,
    );
    let status = if total == 0 {
        l.text("Известных приватов нет", "No known claims")
            .to_owned()
    } else {
        match l {
            Language::Russian => format!(
                "Участки: {}–{} из {total}",
                offset + 1,
                offset + areas.len()
            ),
            Language::English => {
                format!("Areas {}–{} of {total}", offset + 1, offset + areas.len())
            }
        }
    };
    ui::text(
        game,
        batch,
        &ui::clip(game, &status, panel[2] - 16.0),
        [panel[0] + 8.0, panel[1] + 30.0],
        0x8194a6,
        false,
    );
    for (slot, area) in areas.iter().enumerate() {
        let rect = row(panel, slot);
        let name = if area.own { you } else { &area.owner };
        let chosen = selected
            .as_ref()
            .is_some_and(|(owner, own)| *own == area.own && (*own || *owner == area.owner));
        let [x, z] = area.center();
        let place = map::dimension_label_in(&area.dimension, l);
        let detail = match l {
            Language::Russian => format!("X {x:.0} Z {z:.0} · чанков: {} · {place}", area.chunks),
            Language::English => format!("X {x:.0} Z {z:.0} · chunks: {} · {place}", area.chunks),
        };
        ui::button_base(game, batch, rect, name, chosen, mouse);
        for (text, y, color) in [(name, 3.0, 0xe6edf5), (detail.as_str(), 12.0, 0x9fadb9)] {
            ui::text(
                game,
                batch,
                &ui::clip(game, text, rect[2] - 10.0),
                [rect[0] + 5.0, rect[1] + y],
                color,
                false,
            );
        }
    }
}
