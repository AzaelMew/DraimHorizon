//! Teleport and trade request cards on the public Sunrise path, as the native teleport view
//! draws them: up to three cards at the top of the HUD with Accept/Decline and a 60 s bar. Only
//! an exact server request creates a card; a click while the chat screen is open queues the
//! answer, which the next client tick sends as a command on Horizon SMP.
use crate::{
    gui_canvas::{self, Canvas, HostMeasure},
    language::Language,
    teleport as model,
    ui_canvas::Ui,
    ui_style::{self as style, Icon},
};
use mod_api::{ClientHost, DrawContext, HudMode, ScreenView};
use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
    time::Instant,
};

const ID: &str = "draimhorizon";
const LIFETIME_MS: u64 = 60_000;

struct State {
    requests: model::Requests,
    clock: Instant,
    hits: Vec<([f32; 4], u64, bool)>,
    viewport: [f32; 2],
    commands: VecDeque<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            requests: model::Requests::default(),
            clock: Instant::now(),
            hits: Vec::new(),
            viewport: [0.0; 2],
            commands: VecDeque::new(),
        }
    }
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut STATE
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}

fn now(s: &State) -> u64 {
    s.clock.elapsed().as_millis() as u64
}

pub fn reset() {
    state(|s| *s = State::default());
}

/// A server line: true when it is an exact request, which now has a card.
pub fn capture(line: &str) -> bool {
    state(|s| {
        let now = now(s);
        s.requests.capture(line, now)
    })
}

fn on_horizon(host: &dyn ClientHost) -> bool {
    host.client_session()
        .client_server()
        .and_then(|server| server.address)
        .is_some_and(|address| crate::runtime::is_horizon_smp(&address))
}

/// The client tick: sends the chosen answers, only while still on Horizon SMP.
pub fn tick(host: &mut dyn ClientHost) {
    if !host.on(ID) || !on_horizon(&*host) {
        reset();
        return;
    }
    let commands = state(|s| s.commands.drain(..).collect::<Vec<_>>());
    for command in commands {
        if let Err(error) = host.send_chat(&format!("/{command}")) {
            eprintln!("[DraimHorizon] request answer not sent: {error}");
        }
    }
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if !host.on(ID) || host.hud_mode() != HudMode::AllVisible || !on_horizon(host) {
        state(|s| s.hits.clear());
        return;
    }
    if state(|s| {
        let now = now(s);
        s.requests.prune(now);
        s.requests.entries.is_empty()
    }) {
        state(|s| s.hits.clear());
        return;
    }
    let language = crate::public_chat::state(|s| s.settings.language);
    let measure = HostMeasure(host);
    let prefs = crate::public_chat::settings(host).appearance;
    let cursor = host.cursor();
    let _ = draw.draw_gui(&mut |canvas| {
        let viewport = canvas.size();
        let mut recording = Canvas::new(viewport);
        let mut ui = Ui {
            canvas: &mut recording,
            measure: &measure,
            prefs,
        };
        state(|s| {
            let now = now(s);
            s.viewport = viewport;
            s.hits = paint(&mut ui, &s.requests, now, cursor, language);
        });
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
}

/// The cards; returns each button's rectangle, request id and whether it accepts.
fn paint(
    ui: &mut Ui<'_>,
    requests: &model::Requests,
    now: u64,
    mouse: [f32; 2],
    language: Language,
) -> Vec<([f32; 4], u64, bool)> {
    let viewport = ui.canvas.size();
    let w = (viewport[0] - 16.0).clamp(220.0, 310.0);
    let x = (viewport[0] - w) * 0.5;
    let mut hits = Vec::new();
    for (i, r) in requests.entries.iter().take(3).enumerate() {
        let y = 8.0 + i as f32 * 54.0;
        let remain = LIFETIME_MS.saturating_sub(now.saturating_sub(r.at));
        ui.fill([x, y, w, 49.0], 0xeb182331);
        let icon = if r.trade { Icon::Transfer } else { Icon::Pin };
        ui.icon(
            icon,
            [x + 8.0, y + 5.0, 11.0, 11.0],
            ui.prefs.accent.color(),
        );
        let kind = match (r.trade, language) {
            (true, Language::Russian) => "Обмен",
            (false, Language::Russian) => "Телепорт",
            (true, Language::English) => "Trade",
            (false, Language::English) => "Teleport",
        };
        let title = format!(
            "{kind} · {} · {}{}",
            r.name,
            remain.div_ceil(1000),
            language.text("с", "s")
        );
        let title = ui.clip(&title, w - 34.0);
        ui.text(&title, [x + 26.0, y + 6.0], 0xe1e9f5, 1.0);
        for (j, accept, label) in [
            (0, true, language.text("Принять", "Accept")),
            (1, false, language.text("Отклонить", "Decline")),
        ] {
            let rect = [
                x + 8.0 + j as f32 * (w - 16.0) / 2.0,
                y + 21.0,
                (w - 20.0) / 2.0,
                18.0,
            ];
            ui.button(rect, label, false, mouse);
            hits.push((rect, r.id, accept));
        }
        ui.fill([x + 8.0, y + 44.0, w - 16.0, 2.0], 0xff2d3949);
        ui.fill(
            [
                x + 8.0,
                y + 44.0,
                (w - 16.0) * remain as f32 / LIFETIME_MS as f32,
                2.0,
            ],
            0xff87b6ea,
        );
    }
    hits
}

/// A left click on the chat screen: true when it hit a card button, whose answer is queued.
pub fn pressed(host: &dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if !host.on(ID) || screen.id != "chat" || button != 0 {
        return false;
    }
    state(|s| {
        if s.viewport != [screen.rect[2], screen.rect[3]] {
            return false;
        }
        let Some((_, id, accept)) = s
            .hits
            .iter()
            .find(|(rect, _, _)| style::contains(*rect, screen.mouse))
            .copied()
        else {
            return false;
        };
        let now = now(s);
        if let Some(command) = s.requests.choose(id, accept, now) {
            s.commands.push_back(command);
        }
        true
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_canvas::Measure;

    struct Fixed;
    impl Measure for Fixed {
        fn width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
    }

    #[test]
    fn cards_fit_a_minimum_gui_and_answer_the_exact_request() {
        let mut requests = model::Requests::default();
        assert!(requests.capture(
            "Zen0g asks to teleport to you: /tpaccept Zen0g or /tpdeny Zen0g.",
            0
        ));
        assert!(requests.capture(
            "Bob wants to trade with you: /trade accept Bob or /trade deny Bob (60 s).",
            0
        ));
        assert!(!requests.capture(
            "<Eve> Zen0g asks to teleport to you: /tpaccept Eve or /tpdeny Eve.",
            0
        ));
        for language in [Language::Russian, Language::English] {
            let screen = [320.0, 240.0];
            let mut canvas = Canvas::new(screen);
            let mut ui = Ui {
                canvas: &mut canvas,
                measure: &Fixed,
                prefs: style::Preferences::default(),
            };
            let hits = paint(&mut ui, &requests, 30_000, [0.0; 2], language);
            assert_eq!(hits.len(), 4, "two buttons per card");
            for (rect, _, _) in &hits {
                assert!(rect[0] >= 0.0 && rect[0] + rect[2] <= screen[0]);
                assert!(rect[1] >= 0.0 && rect[1] + rect[3] <= screen[1]);
            }
        }
        let teleport = requests.entries[0].id;
        assert_eq!(
            requests.choose(teleport, true, 1_000).as_deref(),
            Some("tpaccept Zen0g")
        );
        let trade = requests.entries[0].id;
        assert_eq!(
            requests.choose(trade, false, 1_000).as_deref(),
            Some("trade deny Bob")
        );
        assert!(requests.entries.is_empty());
    }
}
