//! The server cards and player list on the public Sunrise path: the sidebar's server and economy
//! cards, the custom Tab list with PgUp/PgDn pages and the server tick rate, drawn through the
//! public canvas as the native server UI draws them. The tick rate pairs each `set_time` packet's
//! arrival with the clock the game sets from it, read before the next tick advances it.
use crate::{
    economy::{self, Book, Preferences},
    gui_canvas::{self, Canvas, HostMeasure},
    language::Language,
    server_tps::Sampler,
    ui_canvas::Ui,
    ui_style::Icon,
};
use mod_api::{
    ClientHost, ClientObjective, ClientScore, DisplaySlot, DrawContext, HudMode,
    NumberFormat,
};
use std::{
    ops::ControlFlow,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

const ID: &str = "draimhorizon";
const TAB_LAYER: &str = "minecraft:tab_list";
const TAB_CELL: f32 = 168.0;
const TAB_ROW: f32 = 16.0;
const TAB_HEAD: f32 = 24.0;
const ROW: f32 = 14.0;
const HEAD: f32 = 21.0;
const MARGIN: f32 = 2.0;

static PAGE: AtomicUsize = AtomicUsize::new(0);

struct Frames {
    started: Option<Instant>,
    count: u32,
    fps: f32,
}

static FRAMES: Mutex<Frames> = Mutex::new(Frames {
    started: None,
    count: 0,
    fps: 0.0,
});

/// `render_frame_pre`: frames counted over each second, as the game's own frame counter.
pub fn frame() {
    let mut f = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let started = *f.started.get_or_insert(now);
    f.count += 1;
    let elapsed = now.duration_since(started).as_secs_f32();
    if elapsed >= 1.0 {
        f.fps = f.count as f32 / elapsed;
        f.count = 0;
        f.started = Some(now);
    }
}

struct Tps {
    clock: Instant,
    sampler: Sampler,
    arrived: Option<u64>,
}

static TPS: Mutex<Option<Tps>> = Mutex::new(None);

fn tps<T>(f: impl FnOnce(&mut Tps) -> T) -> T {
    let mut guard = TPS.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| Tps {
        clock: Instant::now(),
        sampler: Sampler::default(),
        arrived: None,
    }))
}

fn settle(host: &dyn ClientHost, s: &mut Tps) {
    if let Some(at) = s.arrived.take()
        && let Some(clock) = host.clock()
    {
        s.sampler.sample(at, clock.game_time);
    }
}

/// `client_packet`: a `set_time` is sampled once the game has applied it, a respawn starts over.
pub fn packet(host: &dyn ClientHost, id: &str) {
    if !host.on(ID) {
        return;
    }
    tps(|s| {
        settle(host, s);
        match id {
            "minecraft:set_time" => s.arrived = Some(s.clock.elapsed().as_millis() as u64),
            "minecraft:respawn" => s.sampler = Sampler::default(),
            _ => {}
        }
    });
}

pub fn tick(host: &dyn ClientHost) {
    if !host.on(ID) {
        reset();
        return;
    }
    let rate = host.tick_rate();
    tps(|s| {
        settle(host, s);
        if let Some(rate) = rate {
            s.sampler.rate(rate.tick_rate, rate.frozen);
        }
    });
}

pub fn reset() {
    *TPS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn tps_label(language: Language) -> String {
    tps(|s| {
        if s.sampler.frozen {
            language.text("TPS: пауза", "TPS: paused").into()
        } else {
            s.sampler
                .value(s.clock.elapsed().as_millis() as u64)
                .map_or("TPS: —".into(), |n| format!("TPS ≈ {n:.1}"))
        }
    })
}

fn tps_value(label: &str) -> Option<f32> {
    label
        .split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find(|part| !part.is_empty())
        .and_then(|part| part.parse().ok())
}

fn health(good: bool, fair: bool) -> u32 {
    if good {
        0x9be6c2
    } else if fair {
        0xf0d68a
    } else {
        0xe39b87
    }
}

fn custom_tab(host: &dyn ClientHost, preferences: &Preferences) -> bool {
    host.on(ID)
        && preferences.flag("custom_tab")
        && host.observed_screen_id().is_none()
        && host.client_session().client_server().is_some_and(|s| !s.integrated_local)
        && host
            .vanilla_key_mapping("key.playerlist")
            .and_then(|key| key.is_down(host))
            .unwrap_or(false)
}

/// `input_key`: PgUp and PgDn turn the custom Tab list's pages while it is held.
pub fn key(host: &dyn ClientHost, key: &str, press: bool) {
    if !press || !custom_tab(host, &crate::public_economy::preferences()) {
        return;
    }
    match key {
        "key.keyboard.page.up" => {
            let _ = PAGE.try_update(Ordering::Relaxed, Ordering::Relaxed, |p| {
                Some(p.saturating_sub(1))
            });
        }
        "key.keyboard.page.down" => {
            PAGE.fetch_add(1, Ordering::Relaxed);
        }
        _ => {}
    }
}

/// One sidebar row: its holder's name as drawn (team prefix and suffix) and its formatted score.
fn sidebar_rows(host: &dyn ClientHost) -> Vec<(String, String)> {
    let Ok(Some(board)) = host.client_scoreboard() else {
        return Vec::new();
    };
    let me = host.local_player().and_then(|p| p.entity().name(host));
    let mut team_slot = None;
    let mut teams: Vec<(String, Vec<String>, String, String)> = Vec::new();
    let _ = board.visit_teams(&mut |team| {
        let mut members = Vec::new();
        let _ = team.visit_members(&mut |member| {
            members.push(member.to_owned());
            ControlFlow::Continue(())
        });
        if let (Some(me), Some(color)) = (&me, team.color())
            && members.iter().any(|m| m == me)
        {
            team_slot = Some(DisplaySlot::TeamSidebar(color));
        }
        let text = |t: Result<mod_api::Text, _>| t.map(|t| host.text_string(&t)).unwrap_or_default();
        teams.push((
            team.name().to_owned(),
            members,
            text(team.copy_prefix()),
            text(team.copy_suffix()),
        ));
        ControlFlow::Continue(())
    });
    let mut rows: Vec<(i32, String, String)> = Vec::new();
    let mut read = |objective: &dyn ClientObjective| {
        let format = objective.copy_number_format().ok().flatten();
        let _ = objective.visit_scores(&mut |score: &dyn ClientScore| {
            let holder = score.holder();
            if holder.starts_with('#') {
                return ControlFlow::Continue(());
            }
            let name = score
                .copy_display()
                .ok()
                .flatten()
                .map(|t| host.text_string(&t))
                .unwrap_or_else(|| holder.to_owned());
            let name = match teams.iter().find(|(_, members, _, _)| members.iter().any(|m| m == holder)) {
                Some((_, _, prefix, suffix)) => format!("{prefix}{name}{suffix}"),
                None => name,
            };
            let own = score.copy_number_format().ok().flatten();
            let value = match own.as_ref().or(format.as_ref()) {
                Some(NumberFormat::Blank) => String::new(),
                Some(NumberFormat::Fixed(text)) => host.text_string(text),
                _ => score.value().to_string(),
            };
            rows.push((score.value(), name, value));
            ControlFlow::Continue(())
        });
    };
    let shown = team_slot
        .and_then(|slot| board.with_slot(slot, &mut read))
        .or_else(|| board.with_slot(DisplaySlot::Sidebar, &mut read));
    if shown.is_none() {
        return Vec::new();
    }
    rows.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
    });
    rows.into_iter().take(15).map(|(_, n, v)| (n, v)).collect()
}

struct Row {
    icon: Option<Icon>,
    label: String,
    value: String,
    color: u32,
}

fn row(icon: Icon, label: &str, value: String, color: u32) -> Row {
    Row {
        icon: Some(icon),
        label: label.into(),
        value,
        color,
    }
}

#[derive(Clone, Copy)]
struct Look {
    scale: i64,
    width: i64,
    corner: i64,
    opacity: i64,
}

struct Corners {
    used: [f32; 4],
    size: [f32; 2],
}

impl Corners {
    fn place(&mut self, corner: u8, w: f32, h: f32) -> (f32, f32) {
        let i = usize::from(corner.min(3));
        let edge = self.used[i] + MARGIN;
        self.used[i] = edge + h;
        let x = if i % 2 == 0 { MARGIN } else { self.size[0] - MARGIN - w };
        let y = if i < 2 { edge } else { self.size[1] - edge - h };
        (x, y)
    }
}

fn value(rows: &[(String, String)], keys: &[&str]) -> Option<String> {
    rows.iter()
        .find(|(k, _)| {
            keys.iter()
                .any(|key| k.trim().trim_end_matches(':').eq_ignore_ascii_case(key))
        })
        .map(|(_, v)| v.trim().to_owned())
}

fn card(ui: &mut Ui<'_>, corners: &mut Corners, look: Look, title: &str, icon: Icon, rows: &[Row]) {
    let size = ui.canvas.size();
    let natural_height = HEAD + 6.0 + rows.len() as f32 * ROW;
    let scale = (look.scale as f32 / 100.0)
        .min((size[1] - 8.0) / natural_height)
        .max(0.25);
    let width = (look.width as f32 * scale).min(size[0] - 12.0);
    let height = natural_height * scale;
    let preferred = look.corner.clamp(0, 3) as u8;
    let (mut x, mut y) = corners.place(preferred, width, height);
    if y < 2.0 || y + height > size[1] - 2.0 {
        (x, y) = corners.place(preferred ^ 1, width, height);
    }
    x = x.clamp(2.0, (size[0] - width - 2.0).max(2.0));
    y = y.clamp(2.0, (size[1] - height - 2.0).max(2.0));
    ui.canvas.push_scale([0.0, 0.0], [scale, scale]);
    let left = x / scale;
    let top = y / scale;
    let w = width / scale;
    let accent = ui.prefs.accent.color();
    ui.fill(
        [left, top, w, height / scale],
        ((look.opacity.clamp(0, 100) as u32 * 255 / 100) << 24) | 0x101c29,
    );
    ui.rounded([left + 5.0, top + 6.0, 2.0, 10.0], 1.0, 0xff000000 | accent);
    ui.icon(icon, [left + 11.0, top + 5.0, 12.0, 12.0], accent);
    let shown = ui.clip(title, w - 42.0);
    ui.text(&shown, [left + 27.0, top + 7.0], 0xbce8d7, 1.0);
    ui.fill([left + 6.0, top + HEAD, w - 12.0, 1.0], 0x22ffffff);
    for (i, r) in rows.iter().enumerate() {
        let at = top + HEAD + 6.0 + i as f32 * ROW;
        if i % 2 == 1 {
            ui.rounded([left + 4.0, at - 2.0, w - 8.0, ROW], 3.0, 0x14ffffff);
        }
        let mut text_x = left + 9.0;
        if let Some(icon) = r.icon {
            ui.icon(icon, [left + 8.0, at, 9.0, 9.0], 0x8da5b8);
            text_x = left + 21.0;
        }
        let value_x = left + w - 8.0 - ui.width(&r.value);
        let label = ui.clip(&r.label, (value_x - text_x - 11.0).max(0.0));
        ui.text(&label, [text_x, at + 1.0], 0x9aacc0, 1.0);
        ui.text(&r.value, [value_x, at + 1.0], r.color, 1.0);
    }
    ui.canvas.pop();
}

struct Sidebar {
    look: Look,
    tps: bool,
    rows: Vec<(String, String)>,
    balance: Option<(i64, u64)>,
    fps: f32,
    language: Language,
}

fn paint_sidebar(ui: &mut Ui<'_>, corners: &mut Corners, s: &Sidebar) {
    let language = s.language;
    let mut performance = vec![row(
        Icon::Gauge,
        "FPS",
        format!("{:.0}", s.fps),
        health(s.fps >= 60.0, s.fps >= 30.0),
    )];
    if s.tps {
        let label = tps_label(language);
        let (value, color) = match tps_value(&label) {
            Some(t) => (format!("{t:.1}"), health(t >= 19.0, t >= 15.0)),
            None => (label.trim_start_matches("TPS:").trim().to_owned(), 0x9aacc0),
        };
        performance.push(row(Icon::Activity, "TPS", value, color));
    }
    performance.push(row(
        Icon::People,
        language.text("Онлайн", "Online"),
        value(&s.rows, &["Online", "Онлайн"]).unwrap_or_else(|| "—".into()),
        0xe6edf5,
    ));
    performance.push(row(
        Icon::Clock,
        language.text("В игре", "Playtime"),
        value(&s.rows, &["Playtime", "Время игры"]).unwrap_or_else(|| "—".into()),
        0xe6edf5,
    ));
    card(
        ui,
        corners,
        s.look,
        language.text("СЕРВЕР · КЛИЕНТ", "SERVER · CLIENT"),
        Icon::Signal,
        &performance,
    );
    let mut money = vec![row(
        Icon::Coins,
        language.text("Баланс", "Balance"),
        s.balance.map_or("—".into(), |(v, _)| economy::fmt(v)),
        0xf0d68a,
    )];
    if ui.canvas.size()[1] >= 230.0 {
        for (i, (k, v)) in s
            .rows
            .iter()
            .filter(|(k, _)| {
                let k = k.trim();
                k.starts_with("1.") || k.starts_with("2.") || k.starts_with("3.")
            })
            .take(3)
            .enumerate()
        {
            let budget = s.look.width as f32 - 64.0 - ui.width(v);
            money.push(Row {
                icon: (i == 0).then_some(Icon::Star),
                label: ui.clip(k.trim(), budget),
                value: v.trim().to_owned(),
                color: 0xb8c9d7,
            });
        }
    }
    card(
        ui,
        corners,
        s.look,
        language.text("ЭКОНОМИКА", "ECONOMY"),
        Icon::Wallet,
        &money,
    );
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

/// `render_gui_post`: the server and economy cards in place of the hidden vanilla sidebar.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    let preferences = crate::public_economy::preferences();
    if !host.on(ID)
        || !preferences.flag("custom_sidebar")
        || host.hud_mode() != HudMode::AllVisible
        || host.local_player().is_none()
        || host
            .observed_screen_id()
            .is_some_and(|screen| screen.id != "chat")
    {
        return;
    }
    let rows = sidebar_rows(host);
    let balance = {
        let mut book = BOOK.lock().unwrap_or_else(|e| e.into_inner());
        let book = book.get_or_insert_with(Book::default);
        book.sidebar(&rows, 0);
        book.balance
    };
    let sidebar = Sidebar {
        look: Look {
            scale: preferences.get("sidebar_scale"),
            width: preferences.get("sidebar_width"),
            corner: preferences.get("sidebar_corner"),
            opacity: preferences.get("sidebar_opacity"),
        },
        tps: preferences.flag("sidebar_tps"),
        rows,
        balance,
        fps: FRAMES.lock().unwrap_or_else(|e| e.into_inner()).fps,
        language: crate::public_chat::settings(host).language,
    };
    let measure = HostMeasure(host);
    let prefs = crate::public_chat::settings(host).appearance;
    let _ = draw.draw_gui(&mut |canvas| {
        let size = canvas.size();
        let mut used = [0.0; 4];
        if let Some((corner, height)) = crate::public_minimap::occupied(size) {
            used[usize::from(corner.min(3))] = height;
        }
        let mut corners = Corners { used, size };
        let mut recording = Canvas::new(size);
        let mut ui = Ui {
            canvas: &mut recording,
            measure: &measure,
            prefs,
        };
        paint_sidebar(&mut ui, &mut corners, &sidebar);
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
}

struct Player {
    uuid: u128,
    name: String,
    latency: i32,
    distance: Option<f64>,
}

/// `gui_layer_pre`: the custom Tab list in place of the vanilla one; true cancels the layer.
pub fn gui_layer(host: &dyn ClientHost, layer: &str, draw: &mut dyn DrawContext) -> bool {
    if layer != TAB_LAYER {
        return false;
    }
    let preferences = crate::public_economy::preferences();
    if !custom_tab(host, &preferences) {
        return false;
    }
    let Ok(Some(list)) = host.client_session().client_tab_list() else {
        return false;
    };
    let mut players = Vec::new();
    let _ = list.visit_entries(&mut |entry| {
        players.push(Player {
            uuid: entry.uuid(),
            name: entry.name().to_owned(),
            latency: entry.latency(),
            distance: None,
        });
        ControlFlow::Continue(())
    });
    let listed: Vec<u128> = players.iter().map(|p| p.uuid).collect();
    let (friends, positions): (Vec<u128>, Vec<(u128, String, [f64; 3])>) =
        crate::client_state::state(|c| {
            let Some(party) = c.party.as_ref() else {
                return Default::default();
            };
            let now = crate::relay_dispatch::now(c);
            (
                party.friends().into_iter().map(|f| f.uuid).collect(),
                party
                    .online(&listed, now)
                    .into_iter()
                    .map(|f| (f.uuid, f.snapshot.dimension, f.snapshot.position))
                    .collect(),
            )
        });
    if preferences.flag("tab_distance")
        && let Some(player) = host.local_player()
        && let Some(own) = player.entity().position(host)
        && let Some(dimension) = player.dimension(host).map(|d| d.to_string())
    {
        for p in &mut players {
            p.distance = positions
                .iter()
                .find(|(uuid, d, _)| *uuid == p.uuid && *d == dimension)
                .map(|(_, _, pos)| {
                    ((own[0] - pos[0]).powi(2) + (own[1] - pos[1]).powi(2) + (own[2] - pos[2]).powi(2))
                        .sqrt()
                });
        }
    }
    let is_friend = |id: u128| friends.contains(&id);
    let by_friends = preferences.flag("tab_friends");
    players.sort_by(|a, b| {
        let friend = if by_friends {
            is_friend(b.uuid).cmp(&is_friend(a.uuid))
        } else {
            std::cmp::Ordering::Equal
        };
        friend.then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    let tab = Tab {
        columns: preferences.get("tab_columns"),
        opacity: preferences.get("tab_opacity"),
        tps: preferences.flag("tab_tps"),
        ping: preferences.flag("tab_ping"),
        language: crate::public_chat::settings(host).language,
    };
    let measure = HostMeasure(host);
    let prefs = crate::public_chat::settings(host).appearance;
    let _ = draw.draw_gui(&mut |canvas| {
        let mut recording = Canvas::new(canvas.size());
        let mut ui = Ui {
            canvas: &mut recording,
            measure: &measure,
            prefs,
        };
        paint_tab(&mut ui, &tab, &players, &is_friend);
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
    true
}

struct Tab {
    columns: i64,
    opacity: i64,
    tps: bool,
    ping: bool,
    language: Language,
}

fn paint_tab(ui: &mut Ui<'_>, tab: &Tab, players: &[Player], is_friend: &dyn Fn(u128) -> bool) {
    let [screen_w, screen_h] = ui.canvas.size();
    let language = tab.language;
    let wanted = if players.len() >= 80 {
        (tab.columns.max(0) as usize).max(4)
    } else {
        tab.columns.max(0) as usize
    };
    let columns = wanted.min(((screen_w - 16.0) / TAB_CELL).max(1.0) as usize).max(1);
    let max_rows = (((screen_h - 52.0) / TAB_ROW).floor() as usize).max(1);
    let per = columns * max_rows;
    let pages = players.len().div_ceil(per).max(1);
    let page = PAGE.load(Ordering::Relaxed).min(pages - 1);
    PAGE.store(page, Ordering::Relaxed);
    let count = players.len().saturating_sub(page * per).min(per);
    let rows = count.div_ceil(columns).max(1);
    let width = (columns as f32 * TAB_CELL + 16.0).min(screen_w - 16.0);
    let cw = (width - 16.0) / columns as f32;
    let height = TAB_HEAD + 8.0 + rows as f32 * TAB_ROW + if pages > 1 { 16.0 } else { 4.0 };
    let x = (screen_w - width) / 2.0;
    let y = 8.0;
    let accent = ui.prefs.accent.color();
    ui.fill(
        [x, y, width, height],
        ((tab.opacity.clamp(0, 100) as u32 * 255 / 100) << 24) | 0x0b1621,
    );
    ui.rounded([x + 8.0, y + 1.0, width - 16.0, 2.0], 1.0, 0xcc000000 | accent);
    ui.icon(Icon::People, [x + 10.0, y + 7.0, 12.0, 12.0], accent);
    let title = if columns == 1 {
        match language {
            Language::Russian => format!("Игроки · {}", players.len()),
            Language::English => format!("Players · {}", players.len()),
        }
    } else {
        match language {
            Language::Russian => format!("DraimHorizons · {} онлайн", players.len()),
            Language::English => format!("DraimHorizons · {} online", players.len()),
        }
    };
    let shown = ui.clip(&title, width - 137.0);
    ui.text(&shown, [x + 27.0, y + 9.0], 0xa9e0d2, 1.0);
    if tab.tps {
        let text = tps_label(language);
        let color = match tps_value(&text) {
            Some(t) => health(t >= 19.0, t >= 15.0),
            None => 0xd0dfe8,
        };
        let shown = text.replace("TPS ≈ ", "").replace("TPS: ", "");
        let tw = ui.width(&shown);
        ui.text(&shown, [x + width - 12.0 - tw, y + 9.0], color, 1.0);
        ui.icon(Icon::Activity, [x + width - 26.0 - tw, y + 7.0, 11.0, 11.0], color);
    }
    ui.fill([x + 8.0, y + TAB_HEAD, width - 16.0, 1.0], 0x22ffffff);
    for (i, player) in players.iter().skip(page * per).take(per).enumerate() {
        let col = i / rows;
        let row = i % rows;
        let left = x + 8.0 + col as f32 * cw;
        let top = y + TAB_HEAD + 6.0 + row as f32 * TAB_ROW;
        let friend = is_friend(player.uuid);
        ui.rounded(
            [left, top, cw - 4.0, TAB_ROW - 2.0],
            3.0,
            if friend { 0x7033474a } else { 0x60233142 },
        );
        ui.rounded(
            [left + 1.0, top + 3.0, 2.0, 8.0],
            1.0,
            if friend { 0xff91cfac } else { 0xff7798b9 },
        );
        ui.canvas.face(player.uuid, [left + 6.0, top + 2.0], 10.0, true, 0xffffffff);
        if friend {
            ui.icon(Icon::Check, [left + 13.0, top + 9.0, 5.0, 5.0], 0xa2d0b7);
        }
        let mut right = left + cw - 9.0;
        if tab.ping {
            let (bars, color) = match player.latency {
                l if l < 0 => (0, 0x8da5b8),
                l if l < 60 => (4, 0x91cfac),
                l if l < 120 => (3, 0x91cfac),
                l if l < 200 => (2, 0xdec184),
                _ => (1, 0xe39b87),
            };
            for n in 0..4 {
                let h = 2.0 + n as f32 * 2.0;
                ui.fill(
                    [right - 11.0 + n as f32 * 3.0, top + 11.0 - h, 2.0, h],
                    if n < bars { 0xff000000 | color } else { 0x40ffffff },
                );
            }
            right -= 14.0;
            if player.latency >= 0 && cw >= 150.0 {
                let ping = player.latency.to_string();
                let tw = ui.width(&ping);
                ui.text(&ping, [right - tw, top + 3.0], 0x8da5b8, 1.0);
                right -= tw + 5.0;
            }
        }
        let distance = player.distance.map(|d| match language {
            Language::Russian => format!("{d:.0}м"),
            Language::English => format!("{d:.0}m"),
        });
        let dw = distance.as_ref().map_or(0.0, |d| ui.width(d) + 5.0);
        let name = ui.clip(&player.name, right - left - 27.0 - dw);
        ui.text(
            &name,
            [left + 20.0, top + 3.0],
            if friend { 0x9be6c2 } else { 0xd0dfe8 },
            1.0,
        );
        if let Some(distance) = distance {
            ui.text(&distance, [right - dw + 2.0, top + 3.0], 0x8fb9c9, 1.0);
        }
    }
    if pages > 1 {
        let text = match language {
            Language::Russian => format!("PgUp / PgDn  ·  Страница {}/{}", page + 1, pages),
            Language::English => format!("PgUp / PgDn  ·  Page {}/{}", page + 1, pages),
        };
        let shown = ui.clip(&text, width - 27.0);
        ui.text(&shown, [x + 10.0, y + height - 12.0], 0x8da5b8, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_stack_in_their_corner_after_the_minimap() {
        let mut corners = Corners {
            used: [100.0, 0.0, 0.0, 0.0],
            size: [400.0, 300.0],
        };
        assert_eq!(corners.place(0, 50.0, 20.0), (MARGIN, 102.0));
        assert_eq!(corners.place(0, 50.0, 20.0), (MARGIN, 124.0));
        assert_eq!(corners.place(3, 50.0, 20.0), (348.0, 278.0));
    }

    #[test]
    fn sidebar_values_match_labels_without_case_or_colon() {
        let rows = vec![
            ("Online:".to_owned(), " 42 ".to_owned()),
            ("время игры".to_owned(), "3h".to_owned()),
        ];
        assert_eq!(value(&rows, &["Online", "Онлайн"]).as_deref(), Some("42"));
        assert_eq!(value(&rows, &["Playtime", "Время игры"]).as_deref(), None);
        assert_eq!(tps_value("TPS ≈ 18.3"), Some(18.3));
        assert_eq!(tps_value("TPS: paused"), None);
    }
}
