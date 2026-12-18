//! The chat cards on the public Sunrise path: in place of the vanilla chat layer, the feed
//! [`crate::public_chat`] keeps is drawn as the native adapter draws it (tabs, pinned important
//! players, inline events, faces, fading), recorded into a [`Canvas`] and replayed into the chat
//! layer's canvas, translated lines included.
use crate::{
    card_layout as card, chat_feed as model, chat_preferences as options,
    gui_canvas::{self, Canvas, HostMeasure, Measure},
    language::Language,
    public_chat::{self, Settings},
    translation_text::TargetLanguage,
    ui_canvas::Ui,
    ui_style as style,
};
use mod_api::{ClientHost, DrawContext, ScreenView};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex},
};

const ID: &str = "draimhorizon";
/// The vanilla layer the cards replace.
pub const CHAT_LAYER: &str = "minecraft:chat";

#[derive(Default)]
struct View {
    /// The chat screen is open: cards stay, tabs and the hint show.
    focused: bool,
    hits: Vec<options::Hit>,
    tab_hits: Vec<([f32; 4], model::Channel)>,
    bounds: Option<[f32; 4]>,
    /// Player name to UUID from the tab list, for faces.
    heads: HashMap<String, u128>,
    layouts: card::Cache,
    snapshot: Option<(u64, TargetLanguage, Arc<Vec<model::Entry>>)>,
}

static VIEW: Mutex<Option<View>> = Mutex::new(None);

fn view<T>(f: impl FnOnce(&mut View) -> T) -> T {
    let mut guard = VIEW.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(View::default))
}

/// Screen tracking: the chat screen opened or closed.
pub fn screen_shown(screen: &ScreenView<'_>, open: bool) {
    if screen.id == "chat" {
        view(|v| {
            v.focused = open;
            if !open {
                v.tab_hits.clear();
            }
        });
    }
}

pub fn reset() {
    view(|v| *v = View::default());
}

fn appearance(host: &dyn ClientHost) -> style::Preferences {
    public_chat::settings(host).appearance
}

/// Whether the cards replace the vanilla chat now.
fn active(host: &dyn ClientHost) -> Option<Settings> {
    if !host.on(ID) {
        return None;
    }
    let settings = public_chat::settings(host);
    settings.modern.then_some(settings)
}

fn hidden(hud: mod_api::HudMode, focused: bool, visibility: i32) -> bool {
    visibility >= 2 || (hud != mod_api::HudMode::AllVisible && !focused)
}

fn focused_vanilla_origin(replacing: bool, focused: bool, width: i32) -> Option<i32> {
    // ChatScreen draws its own focused history outside the cancellable HUD chat slot.
    // This public placement hook moves only that history; the input and widgets stay put.
    (replacing && focused).then(|| width.max(0).saturating_add(4096))
}

pub fn customize_overlay(host: &dyn ClientHost, event: &mut mod_api::CustomizeChatOverlayEvent) {
    if let Some(x) = focused_vanilla_origin(active(host).is_some(), event.focused, event.gui_width) {
        event.x = x;
    }
}

/// `gui_layer_pre` for every layer: true cancels vanilla's chat layer, after drawing the cards.
pub fn gui_layer(host: &dyn ClientHost, layer: &str, draw: &mut dyn DrawContext) -> bool {
    if layer != CHAT_LAYER {
        return false;
    }
    let Some(settings) = active(host) else {
        return false;
    };
    // The player's Chat option: hidden shows nothing, "commands only" no player chat.
    let visibility = host.chat_options().visibility;
    if hidden(host.hud_mode(), view(|v| v.focused), visibility.into()) {
        view(|v| {
            v.hits.clear();
            v.bounds = None;
        });
        return true;
    }
    let show_players = visibility == 0;
    refresh_heads(host);
    let measure = HostMeasure(host);
    let prefs = appearance(host);
    let mouse = host.cursor();
    let smp = public_chat::on_horizon(host);
    let _ = draw.draw_gui(&mut |canvas| {
        let mut recording = Canvas::new(canvas.size());
        paint(
            &mut recording,
            &measure,
            prefs,
            &settings,
            show_players,
            mouse,
            smp,
        );
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
    true
}

/// Draw with the shared UI into a screen's canvas: record, then replay.
pub fn draw_on_screen(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    mut paint: impl FnMut(&dyn ClientHost, &mut Ui<'_>),
) {
    let measure = HostMeasure(host);
    let prefs = appearance(host);
    let _ = draw.draw_gui(&mut |canvas| {
        let mut recording = Canvas::new(canvas.size());
        paint(
            host,
            &mut Ui {
                canvas: &mut recording,
                measure: &measure,
                prefs,
            },
        );
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
}

fn refresh_heads(host: &dyn ClientHost) {
    if view(|v| !v.heads.is_empty()) && public_chat::state(|s| s.feed.entries.is_empty()) {
        return;
    }
    let heads = crate::public_session::players(host).0.into_iter()
        .map(|(uuid, name)| (name, uuid)).collect();
    view(|v| v.heads = heads);
}

#[derive(Clone, Copy)]
struct PaintContext {
    language: Language,
    preferences: options::Preferences,
    layout: options::Layout,
    now: u64,
    focused: bool,
    translate: bool,
    line_limit: usize,
    /// Entries arrive newest first, so fading is monotonic; false for the reordered pinned rows.
    age_ordered: bool,
}

fn label(entry: &model::Entry, language: Language) -> Cow<'_, str> {
    card::label(entry, language)
}
pub fn team_selected(host: &dyn ClientHost) -> bool {
    active(host).is_some()
        && public_chat::state(|s| s.tabs.selected == model::Channel::Team)
}

fn paint(
    canvas: &mut Canvas,
    measure: &dyn Measure,
    prefs: style::Preferences,
    settings: &Settings,
    show_players: bool,
    cursor: [f32; 2],
    smp: bool,
) {
    let focused = view(|v| v.focused);
    let language = settings.language;
    let target = settings.translation.incoming;
    let p = settings.preferences;
    let (entries, now, scroll, channel, unread, friends, failed) = public_chat::state(|s| {
        if focused && s.feed.scroll == 0 {
            s.tabs.read();
        }
        let revision = s.feed.revision;
        let entries = view(|v| match &v.snapshot {
            Some((at, t, entries)) if *at == revision && *t == target => entries.clone(),
            _ => {
                let entries = Arc::new(s.feed.snapshot(target));
                v.snapshot = Some((revision, target, entries.clone()));
                entries
            }
        });
        (
            entries,
            s.started.elapsed().as_millis() as u64,
            s.feed.scroll,
            if focused {
                s.tabs.selected
            } else {
                model::Channel::All
            },
            model::Channel::TABS.map(|tab| s.tabs.unread(tab)),
            s.friends.clone(),
            s.translation_failed_recently(),
        )
    });
    let viewport = canvas.size();
    let layout = options::Layout::new(
        p,
        if focused {
            [viewport[0], (viewport[1] - 18.0).max(60.0)]
        } else {
            viewport
        },
    );
    let context = PaintContext {
        language,
        preferences: p,
        layout,
        now,
        focused,
        line_limit: 24,
        age_ordered: true,
        translate: settings.translate,
    };
    let important = |name: &str| {
        let friend = friends.iter().any(|f| f.eq_ignore_ascii_case(name));
        settings.priority.rule(name, friend).is_some()
    };
    let main_entry = |e: &model::Entry| {
        e.kind.is_chat()
            || e.kind.is_system()
            || (p.notifications == options::NotificationStyle::Inline && event_entry(e, p))
    };
    let mut ui = Ui {
        canvas,
        measure,
        prefs,
    };
    let mut hits = Vec::new();
    let mut tab_hits = Vec::new();
    ui.canvas.push_clip({
        let [x, y, w, h] = layout.bounds;
        [x, y, x + w, y + h]
    });
    ui.canvas
        .push_scale([0.0, 0.0], [layout.scale, layout.scale]);
    let mut region = layout.main;
    if focused && region[3] >= 34.0 {
        let tabs = model::Channel::tabs(smp);
        let width = region[2] / tabs.len() as f32;
        let mouse = cursor.map(|n| n / layout.scale);
        for (i, &tab) in tabs.iter().enumerate() {
            let name = tab.label(language);
            let caption = match unread[i] {
                0 => name.to_owned(),
                1..=99 => format!("{name} {}", unread[i]),
                _ => format!("{name} 99+"),
            };
            let r = [region[0] + i as f32 * width, region[1], width - 1.0, 14.0];
            ui.button(r, &caption, tab == channel, mouse);
            tab_hits.push((layout.screen(r), tab));
        }
        region[1] += 16.0;
        region[3] -= 16.0;
    }
    let priority = &settings.priority;
    if priority.tray && channel == model::Channel::All {
        let mut names = std::collections::HashSet::new();
        let window = u64::from(priority.seconds) * 1000;
        let mut pinned: Vec<_> = entries
            .iter()
            .rev()
            .take_while(|e| !e.archived && now.saturating_sub(e.at) < window)
            .filter(|e| {
                e.auction.is_some()
                    || (show_players
                        && e.kind == model::Kind::Message
                        && priority
                            .rule(
                                &e.name,
                                friends.iter().any(|f| f.eq_ignore_ascii_case(&e.name)),
                            )
                            .is_some_and(|r| r.pinned)
                        && names.insert(e.name.to_ascii_lowercase()))
            })
            .collect();
        pinned.sort_by_key(|e| e.auction.is_none());
        pinned.truncate(priority.rows as usize);
        if !pinned.is_empty() {
            let height = (pinned.len() as f32 * 42.0).min(region[3] * 0.45);
            let pin = [region[0], region[1], region[2], height];
            let mut pinned_context = context;
            pinned_context.layout.top = true;
            pinned_context.line_limit = 2;
            pinned_context.age_ordered = false;
            pinned_context.preferences.duration = priority.seconds;
            paint_region(
                &mut ui,
                settings,
                &friends,
                pinned.into_iter(),
                pin,
                pinned_context,
                &mut hits,
            );
            region[1] += height + 3.0;
            region[3] = (region[3] - height - 3.0).max(20.0);
        }
    }
    let main = entries
        .iter()
        .rev()
        .filter(|e| {
            let important = e.kind.is_chat() && important(&e.name);
            main_entry(e)
                && !model::hidden_by_global_off(p, e.kind, important)
                && channel.shows_with_friends(e, important)
                && (show_players || !e.kind.is_chat())
        })
        .skip(if focused { scroll } else { 0 });
    paint_region(
        &mut ui, settings, &friends, main, region, context, &mut hits,
    );
    if channel == model::Channel::All
        && let Some(region) = layout.events
    {
        paint_region(
            &mut ui,
            settings,
            &friends,
            entries.iter().rev().filter(|e| event_entry(e, p)),
            region,
            context,
            &mut hits,
        );
    }
    ui.canvas.pop();
    ui.canvas.pop();
    if focused {
        if let Some(id) = options::hit_at(&hits, cursor)
            && let Some(e) = entries.iter().find(|e| {
                e.id == id && matches!(e.kind, model::Kind::Death | model::Kind::Presence)
            })
        {
            ui.tooltip(
                &format!(
                    "{} · {}",
                    e.name,
                    e.display_body(context.translate, language)
                ),
                cursor,
            );
        }
        let [x, y, w, h] = layout.bounds;
        let hint = if scroll > 0 {
            format!("{} ↑ {scroll}", language.text("История", "History"))
        } else {
            let status = if !settings.translate {
                language.text("выкл.", "off")
            } else if failed {
                language.text("последний перевод не удался", "last translation failed")
            } else {
                language.text("автоперевод", "auto-translate")
            };
            format!("{}: {status}", target.code().to_ascii_uppercase())
        };
        let toggle = language.text("ЛКМ: оригинал / перевод", "Click: original / translation");
        ui.canvas.push_clip([x, y + h, x + w, y + h + 14.0]);
        ui.text(
            &format!("{hint} · {toggle}"),
            [x + 2.0, y + h + 4.0],
            0xa99eff,
            1.0,
        );
        ui.canvas.pop();
    }
    view(|v| {
        v.hits = hits;
        v.tab_hits = tab_hits;
        v.bounds = Some(layout.bounds);
    });
}

fn event_entry(entry: &model::Entry, p: options::Preferences) -> bool {
    p.notifications != options::NotificationStyle::Off
        && match entry.kind {
            model::Kind::Presence => p.presence,
            model::Kind::Death => p.deaths,
            _ => false,
        }
}

/// The wrapped rows of one card, cached until any layout input changes.
fn card_rows(
    measure: &dyn Measure,
    e: &model::Entry,
    context: &PaintContext,
    compact: bool,
    inline: bool,
    width: f32,
    max_rows: usize,
) -> Arc<Vec<String>> {
    // The public host names no font generation; a resource reload keeps widths in GUI pixels,
    // and every other input (text, width, language, style) is part of the key.
    let font = card::FontId { atlas: 0, epoch: 0 };
    let ctx = card::Context {
        language: context.language,
        ui_language: context.language,
        translate: context.translate,
        presence_style: context.preferences.presence_style,
        compact,
        inline,
    };
    let width_of = |s: &str| measure.width(s);
    let full_inputs = card::Inputs::new(e, &ctx, font, width, card::Variant::Full);
    let full = match view(|v| v.layouts.get(&full_inputs)) {
        Some(rows) => rows,
        None => {
            let rows = Arc::new(card::build(e, &ctx, width, width_of));
            view(|v| v.layouts.insert(&full_inputs, rows.clone()));
            rows
        }
    };
    if full.len() <= max_rows {
        return full;
    }
    let cut_inputs = full_inputs.variant(card::Variant::Cut(max_rows as u32));
    match view(|v| v.layouts.get(&cut_inputs)) {
        Some(rows) => rows,
        None => {
            let rows = Arc::new(card::cut(&full, max_rows, width, width_of));
            view(|v| v.layouts.insert(&cut_inputs, rows.clone()));
            rows
        }
    }
}

fn paint_region<'a>(
    ui: &mut Ui<'_>,
    settings: &Settings,
    friends: &[String],
    entries: impl Iterator<Item = &'a model::Entry>,
    region: [f32; 4],
    context: PaintContext,
    hits: &mut Vec<options::Hit>,
) {
    let p = context.preferences;
    let mut y = if context.layout.top {
        region[1]
    } else {
        region[1] + region[3]
    };
    for e in entries {
        let faded = model::fade(e, context.now, context.focused, p.duration);
        let alpha = faded
            * style::entrance(
                context.now.saturating_sub(e.created_at) as f32 / 1000.0,
                ui.prefs.motion,
            );
        if alpha <= 0.0 {
            if faded <= 0.0 && !context.focused && context.age_ordered {
                break;
            }
            continue;
        }
        let compact = e.auction.is_none()
            && (e.kind == model::Kind::Presence
                || e.kind == model::Kind::Death
                || !e.kind.is_chat()
                    && matches!(
                        p.notifications,
                        options::NotificationStyle::Compact | options::NotificationStyle::Inline
                    ));
        let inline = e.kind.is_chat() || compact;
        let badge_width = if e.kind.is_chat() {
            ui.width(e.source_language.as_deref().unwrap_or("??")) + 4.0
        } else {
            0.0
        };
        let presence_mark = if e.kind == model::Kind::Presence
            && e.joined.is_some()
            && p.presence_style == options::PresenceStyle::Icons
        {
            15.0
        } else {
            0.0
        };
        let inset = 29.0 + badge_width + presence_mark;
        let available = if context.layout.top {
            region[1] + region[3] - y
        } else {
            y - region[1]
        };
        let metrics = options::CardMetrics::new(p.compact_messages, inline, compact);
        let max_rows = metrics.max_rows(available).min(context.line_limit);
        if max_rows == 0 {
            break;
        }
        let width = region[2] - inset;
        let rows = card_rows(ui.measure, e, &context, compact, inline, width, max_rows);
        let h = metrics.height(rows.len());
        if h > available {
            break;
        }
        let card_y = if context.layout.top {
            let at = y;
            y += h + metrics.gap;
            at
        } else {
            y -= h;
            let at = y;
            y -= metrics.gap;
            at
        };
        let rect = [region[0], card_y, region[2], h];
        let head = view(|v| v.heads.get(&e.name).copied());
        ui.canvas.push_clip([
            region[0],
            region[1],
            region[0] + region[2],
            region[1] + region[3],
        ]);
        draw_card(
            ui,
            settings,
            friends,
            e,
            rect,
            &rows,
            alpha,
            head,
            context.focused || !context.translate,
            compact,
            metrics,
        );
        ui.canvas.pop();
        if let Some(rect) =
            options::intersection(context.layout.screen(rect), context.layout.screen(region))
        {
            hits.push(options::Hit { id: e.id, rect });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    ui: &mut Ui<'_>,
    settings: &Settings,
    friends: &[String],
    entry: &model::Entry,
    rect: [f32; 4],
    rows: &[String],
    alpha: f32,
    head: Option<u128>,
    focused: bool,
    compact: bool,
    metrics: options::CardMetrics,
) {
    let [x, y, w, h] = rect;
    let language = settings.language;
    let presence = entry.kind == model::Kind::Presence;
    let friend = friends.iter().any(|f| f.eq_ignore_ascii_case(&entry.name));
    let rule = settings.priority.rule(&entry.name, friend);
    let color = entry
        .auction
        .map(|n| n.color())
        .or_else(|| matches!(entry.kind, model::Kind::Whisper(_)).then_some(0xd1a7ff))
        .or_else(|| rule.as_ref().map(|r| r.color))
        .unwrap_or(match entry.kind {
            model::Kind::Presence if entry.joined == Some(false) => 0xe1c69e,
            model::Kind::Presence => 0xa2d0b7,
            model::Kind::Death => 0xdfa8b5,
            _ => ui.prefs.accent.color(),
        });
    let color = if presence {
        options::presence_color(entry.joined, rule.is_some())
    } else {
        color
    };
    let a = (alpha * 255.0) as u32;
    let background = ((alpha * 255.0 * settings.preferences.opacity) as u32) << 24 | 0x151a26;
    ui.fill(rect, background);
    ui.fill([x, y, 2.0, h], a << 24 | color);
    let mut tx = x + 6.0;
    if entry.name.is_empty() {
        ui.icon_tinted(
            style::Icon::Info,
            [tx + 2.0, y + metrics.face_y + 1.0, 10.0, 10.0],
            a << 24 | color,
        );
        tx += 17.0;
    } else {
        // The default skin of UUID 0 stands in while the author is not in the tab list.
        ui.canvas.face(
            head.unwrap_or(0),
            [x + 6.0, y + metrics.face_y],
            metrics.face_size as f32,
            true,
            a << 24 | 0xffffff,
        );
        tx += 17.0;
    }
    let name = label(entry, language);
    if compact {
        if let Some(row) = rows.first() {
            if presence {
                if settings.preferences.presence_style == options::PresenceStyle::Icons
                    && entry.joined.is_some()
                {
                    ui.icon_tinted(
                        if entry.joined == Some(true) {
                            style::Icon::Plus
                        } else {
                            style::Icon::Minus
                        },
                        [tx, y + metrics.text_y - 1.0, 10.0, 10.0],
                        a << 24 | color,
                    );
                    tx += 15.0;
                }
                ui.text(row, [tx, y + metrics.text_y], color, alpha);
                return;
            }
            ui.text(
                row,
                [tx, y + metrics.text_y],
                if entry.kind == model::Kind::Death {
                    0xdfa8b5
                } else {
                    0xe7eaf2
                },
                alpha,
            );
        }
    } else if entry.kind.is_chat() {
        let prefix = entry.chat_prefix(&name, language);
        for (i, row) in rows.iter().enumerate() {
            let line_y = y + metrics.text_y + i as f32 * 10.0;
            if i == 0
                && let Some(body) = row.strip_prefix(&prefix)
            {
                ui.text(&prefix, [tx, line_y], color, alpha);
                let offset = ui.width(&prefix);
                ui.text(body, [tx + offset, line_y], 0xe7eaf2, alpha);
            } else {
                ui.text(row, [tx, line_y], 0xe7eaf2, alpha);
            }
        }
        if let Some(last) = rows.last() {
            let offset = ui.width(last) + 4.0;
            ui.text(
                entry.source_language.as_deref().unwrap_or("??"),
                [
                    tx + offset,
                    y + metrics.text_y + (rows.len() - 1) as f32 * 10.0,
                ],
                0x8b95a5,
                alpha,
            );
        }
    } else {
        ui.text(&name, [tx, y + metrics.header_y], color, alpha);
        if entry.show_original {
            ui.text(
                language.text("ОРИГ", "ORIG"),
                [x + w - 29.0, y + metrics.header_y],
                0x7e899f,
                alpha,
            );
        } else if entry.translated.is_some() && !focused {
            ui.text(
                &entry.translation_language.tag(),
                [x + w - 17.0, y + metrics.header_y],
                0x7e899f,
                alpha,
            );
        }
        for (i, row) in rows.iter().enumerate() {
            ui.text(
                row,
                [tx, y + metrics.body_y + i as f32 * 10.0],
                0xe7eaf2,
                alpha,
            );
        }
    }
}

/// The wheel over the cards while the chat screen is open scrolls the history.
pub fn scrolled(host: &dyn ClientHost, screen: &ScreenView<'_>, amount: f64) -> bool {
    if screen.id != "chat" || active(host).is_none() || !in_cards(screen.mouse) {
        return false;
    }
    public_chat::state(|s| {
        let count = s.feed.entries.iter().filter(|e| s.main_entry(e)).count();
        if amount > 0.0 {
            s.feed.scroll = (s.feed.scroll + 3).min(count.saturating_sub(1));
        } else if amount < 0.0 {
            s.feed.scroll = s.feed.scroll.saturating_sub(3);
        }
    });
    true
}

fn in_cards(point: [f32; 2]) -> bool {
    view(|v| v.bounds.is_some_and(|rect| options::contains(rect, point)))
}

/// A click over the cards: a tab switches the channel, a card toggles original and translation.
/// Vanilla's invisible chat links under the cards are not clicked.
pub fn pressed(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if screen.id != "chat" || active(host).is_none() || !in_cards(screen.mouse) {
        return false;
    }
    if button == 0 {
        let tab = view(|v| {
            v.tab_hits
                .iter()
                .find(|(r, _)| options::contains(*r, screen.mouse))
                .map(|(_, tab)| *tab)
        });
        let card = view(|v| options::hit_at(&v.hits, screen.mouse));
        public_chat::state(|s| {
            if let Some(tab) = tab {
                s.tabs.selected = tab;
                s.feed.scroll = 0;
            } else if let Some(id) = card {
                s.feed.toggle_original(id);
            }
        });
        if tab.is_some() {
            view(|v| v.hits.clear());
        }
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn focused_vanilla_history_moves_outside_the_viewport_only_when_replaced() {
        for width in [0, 240, 1920, i32::MAX] {
            let x = super::focused_vanilla_origin(true, true, width).unwrap();
            assert!(x > width || width == i32::MAX);
            assert_eq!(super::focused_vanilla_origin(false, true, width), None);
            assert_eq!(super::focused_vanilla_origin(true, false, width), None);
        }
    }
    use super::*;
    use crate::gui_canvas::Op;

    struct Fixed;

    #[test]
    fn hidden_hud_keeps_chat_only_while_typing_and_chat_hidden_always_wins() {
        use mod_api::HudMode::*;
        for hud in [AllVisible, NoHud, AllHidden] {
            for focused in [false, true] {
                assert!(hidden(hud, focused, 2));
                for visibility in [0, 1] {
                    assert_eq!(hidden(hud, focused, visibility), hud != AllVisible && !focused);
                }
            }
        }
    }
    impl Measure for Fixed {
        fn width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
    }

    fn texts(ops: &[Op], out: &mut Vec<String>) {
        for op in ops {
            match op {
                Op::Text { text, .. } => out.push(text.clone()),
                Op::Scope { children, .. } => texts(children, out),
                _ => {}
            }
        }
    }

    #[test]
    fn captured_lines_paint_as_cards_inside_the_chat_bounds() {
        public_chat::state(|s| {
            *s = Default::default();
            s.settings.language = Language::English;
        });
        reset();
        let settings = public_chat::state(|s| {
            for line in ["<Alex> hello there", "<Sam> hi"] {
                let now = s.started.elapsed().as_millis() as u64;
                s.feed.push_with(line, now, s.settings.preferences);
            }
            s.settings.clone()
        });
        let mut canvas = Canvas::new([480.0, 270.0]);
        // Without motion a new card shows at once instead of fading in over 160 ms.
        let appearance = style::Preferences {
            motion: false,
            ..style::Preferences::default()
        };
        paint(&mut canvas, &Fixed, appearance, &settings, true, [0.0, 0.0], false);
        let ops = canvas.finish();
        let mut drawn = Vec::new();
        texts(&ops, &mut drawn);
        assert!(drawn.iter().any(|t| t.contains("hello there")), "{drawn:?}");
        assert!(
            drawn.iter().any(|t| t == "hi" || t.contains("hi")),
            "{drawn:?}"
        );
        let bounds = view(|v| v.bounds).expect("bounds recorded");
        assert_eq!(view(|v| v.hits.len()), 2);
        assert!(view(|v| v
            .hits
            .iter()
            .all(|h| options::intersection(h.rect, bounds).is_some())));
        // Everything is drawn inside the chat bounds' clip.
        assert!(matches!(
            &ops[..],
            [Op::Scope {
                scissor: Some(_),
                ..
            }]
        ));

        // A finished translation replaces the body for the incoming target; the original stays
        // one click away (toggle_original), so it is no longer drawn by default.
        let settings = public_chat::state(|s| {
            let id = s
                .feed
                .entries
                .iter()
                .find(|e| e.original.contains("hello there"))
                .map(|e| e.id)
                .unwrap();
            let target = s.settings.translation.incoming;
            s.feed.translate(id, "привет всем".into(), target);
            s.settings.clone()
        });
        let mut canvas = Canvas::new([480.0, 270.0]);
        paint(&mut canvas, &Fixed, appearance, &settings, true, [0.0, 0.0], false);
        let mut drawn = Vec::new();
        texts(&canvas.finish(), &mut drawn);
        assert!(drawn.iter().any(|t| t.contains("привет всем")), "{drawn:?}");
        assert!(
            !drawn.iter().any(|t| t.contains("hello there")),
            "{drawn:?}"
        );
    }
}
