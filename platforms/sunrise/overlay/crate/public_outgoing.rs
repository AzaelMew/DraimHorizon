//! Outgoing chat translation on the public Sunrise path. `client_chat` takes a typed line before it
//! is signed; when outgoing translation is on and the line needs it, the line waits in the same
//! bounded queue as on Horizon while the provider works off the game thread, then goes out through
//! `send_chat`, split into 256-unit parts one second apart. Lines this module sends pass back
//! through `client_chat` untouched. `/r` replies are translated after their bound `/msg` prefix.
use crate::{
    language::Language,
    outgoing::{self as model, TranslationTargets},
    public_chat,
    relay_transport::translation::Translator,
    ui_canvas::Ui,
};
use mod_api::{ClientHost, Text};
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

const ID: &str = "draimhorizon";
/// The setting file that turns outgoing translation off when it holds `false`.
const ENABLED_SETTING: &str = "chat_outgoing_en";
/// A send failure turns the chat button red for this long.
const FAILURE_SHOWN: Duration = Duration::from_secs(60);
/// Lines handed to `send_chat` whose `client_chat` echo has not come back yet.
const OWN_LIMIT: usize = 16;

fn packet_parts(prefix: &str, text: &str) -> Option<Vec<String>> {
    if !prefix.is_empty() {
        return model::split_after(prefix, text);
    }
    // ClientHost::send_chat interprets an initial slash as a command before firing client_chat.
    // Reserve one UTF-16 unit so any split part can retain a space before a literal slash.
    Some(model::split_after(" ", text)?.into_iter().map(|line| {
        let body = line.strip_prefix(' ').expect("split prefix");
        if body.starts_with('/') { line } else { body.to_owned() }
    }).collect())
}

#[derive(Default)]
struct State {
    scope: Option<String>,
    queue: model::Queue,
    worker: Option<Translator>,
    worker_targets: Option<TranslationTargets>,
    worker_key: Option<String>,
    parts: VecDeque<String>,
    own: VecDeque<String>,
    clock: Option<Instant>,
    last: u64,
    failed_at: Option<Instant>,
}

impl State {
    fn now(&mut self) -> u64 {
        self.clock
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_millis() as u64
    }

    /// Queue `body` after `prefix` (empty for chat, `/msg name ` for a reply). Returns the queue's
    /// refusal text when it is full.
    fn push(
        &mut self,
        prefix: &str,
        body: &str,
        translate: bool,
        targets: TranslationTargets,
        key: Option<String>,
        language: Language,
    ) -> Result<(), &'static str> {
        let now = self.now();
        let id = self
            .queue
            .push_after(prefix, body, now, translate, language)?;
        if translate {
            if self.worker_targets != Some(targets) || self.worker_key != key {
                self.worker = None;
            }
            self.worker_key = key.clone();
            let worker = self.worker.get_or_insert_with(|| {
                Translator::with_policy(targets.outgoing, targets.policy(true), key, None)
            });
            self.worker_targets = Some(targets);
            let deadline = Instant::now() + Duration::from_millis(model::WAIT_MS - 500);
            if !worker.submit_until(id, body, deadline) {
                self.queue.complete(id, None);
            }
        }
        Ok(())
    }

    /// The next part to send, at most one a second.
    fn next_part(&mut self) -> Option<String> {
        let now = self.now();
        if let Some(worker) = &self.worker {
            while let Some((id, result)) = worker.poll() {
                self.queue.complete(id, result);
            }
        }
        if self.parts.is_empty()
            && let Some((prefix, text, failed)) = self.queue.pop(now)
        {
            let lines = packet_parts(&prefix, &text);
            if failed || lines.is_none() {
                self.failed_at = Some(Instant::now());
            }
            // Each part already carries the prefix and fits the 256-unit packet.
            self.parts.extend(lines.unwrap_or_default());
        }
        if now.saturating_sub(self.last) < 1000 {
            return None;
        }
        let part = self.parts.pop_front()?;
        self.last = now;
        // Commands do not pass through client_chat, so only chat lines are remembered.
        if !part.starts_with('/') {
            if self.own.len() >= OWN_LIMIT {
                self.own.pop_front();
            }
            self.own.push_back(part.clone());
        }
        Some(part)
    }

    fn busy(&self) -> bool {
        !self.queue.messages.is_empty() || !self.parts.is_empty()
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

pub fn reset() {
    state(|s| *s = State::default());
}

fn settings_dir(host: &dyn ClientHost) -> std::path::PathBuf {
    crate::data_storage::settings_data_dir(|| {
        host.instance_dir()
            .join("sunrise-mods/.sunrise-mod-data")
            .join(ID)
    })
}

pub fn enabled(host: &dyn ClientHost) -> bool {
    public_chat::settings(host).outgoing_enabled
}

fn set_enabled(host: &dyn ClientHost, on: bool) {
    let dir = settings_dir(host);
    if std::fs::create_dir_all(&dir).and_then(|()| {
        std::fs::write(dir.join(ENABLED_SETTING), if on { "true" } else { "false" })
    }).is_ok() {
        public_chat::state(|s| s.settings.outgoing_enabled = on);
    }
}

/// Whether `body` goes through the provider: outgoing on, and the text needs this target.
fn translates(host: &dyn ClientHost, targets: TranslationTargets, body: &str) -> bool {
    enabled(host)
        && targets
            .outgoing
            .should_translate(targets.policy(true).source, body)
}

/// `client_chat`: true takes the line (cancel); it is sent later, translated or not, so lines
/// typed after it keep their order.
pub fn typed(host: &mut dyn ClientHost, message: &str) -> bool {
    if !host.on(ID) {
        return false;
    }
    if state(|s| {
        let own = s.own.iter().position(|m| m == message);
        own.map(|i| s.own.remove(i)).is_some()
    }) {
        return false;
    }
    let text = message.trim();
    if text.is_empty() || public_chat::session_scope(&*host).is_none() {
        return false;
    }
    let (targets, key, language) = public_chat::translation_settings(&*host);
    let translate = translates(&*host, targets, text);
    let scope = public_chat::session_scope(&*host);
    let result = state(|s| {
        if s.scope != scope {
            *s = State {
                scope: scope.clone(),
                ..State::default()
            };
        }
        if !translate && !s.busy() {
            return None;
        }
        Some(s.push("", text, translate, targets, key, language))
    });
    match result {
        None => false,
        Some(Ok(())) => true,
        Some(Err(error)) => {
            let _ = host.chat_line(Text::literal(error));
            true
        }
    }
}

/// `/r` with outgoing translation: queue the reply's text after its bound `/msg` prefix. Returns
/// false when the reply should be sent as typed.
pub fn command_text(host: &mut dyn ClientHost, prefix: &str, body: &str, force: bool) -> bool {
    let (targets, key, language) = public_chat::translation_settings(&*host);
    let translate = translates(&*host, targets, body);
    let scope = public_chat::session_scope(&*host);
    let result = state(|s| {
        if s.scope != scope {
            *s = State {
                scope: scope.clone(),
                ..State::default()
            };
        }
        if !force && !translate && !s.busy() {
            return None;
        }
        Some(s.push(prefix, body, translate, targets, key, language))
    });
    match result {
        None => false,
        Some(Ok(())) => true,
        Some(Err(error)) => {
            let _ = host.chat_line(Text::literal(error));
            true
        }
    }
}

/// Once a client tick: send the next ready part. The lock is released before `send_chat`.
pub fn tick(host: &mut dyn ClientHost) {
    let scope = public_chat::session_scope(&*host);
    if !host.on(ID) || scope.is_none() {
        state(|s| {
            if s.scope.is_some() {
                *s = State::default();
            }
        });
        return;
    }
    let part = state(|s| {
        if s.scope != scope {
            *s = State {
                scope,
                ..State::default()
            };
            return None;
        }
        s.next_part()
    });
    if let Some(part) = part
        && let Err(error) = host.send_chat(&part)
    {
        state(|s| s.failed_at = Some(Instant::now()));
        let _ = host.chat_line(Text::literal(format!("[DraimHorizons] {error}")));
    }
}

fn failed_lately() -> bool {
    state(|s| s.failed_at.is_some_and(|at| at.elapsed() < FAILURE_SHOWN))
}

/// The direction button on the chat screen, left of the input box.
pub fn button(size: [f32; 2]) -> [f32; 4] {
    model::translation_button(size)
}

/// Shrink the chat input so it starts after the button, as the native layout does.
pub fn layout_input(screen: &mod_api::ScreenView<'_>, widgets: &mut dyn mod_api::ScreenWidgets) {
    if screen.id != "chat" || screen.mod_screen.is_some() { return; }
    let [_, _, width, height] = screen.rect;
    let input = input_bounds(widgets.children().iter().map(|c| (c.id, c.rect)), [width, height]);
    if let Some((id, rect)) = input { widgets.set_bounds(id, rect); }
}

fn input_bounds<T: Copy>(children: impl Iterator<Item = (T, [f32; 4])>, size: [f32; 2]) -> Option<(T, [f32; 4])> {
    if !size.iter().all(|v| v.is_finite() && *v > 0.0) { return None; }
    let button = button(size);
    let start = (button[0] + button[2]).ceil() + 4.0;
    // The main EditBox is the widest 12px bottom-row child; the bed button is separate.
    let (id, rect) = children.filter(|(_, r)| r.iter().all(|v| v.is_finite())
        && (r[1] - (size[1] - 12.0)).abs() < 1.0 && r[2] > 0.0 && r[3] > 0.0 && r[3] <= 14.0)
        .max_by(|a, b| a.1[2].total_cmp(&b.1[2]))?;
    let next = [start, rect[1], (size[0] - start - 4.0).max(32.0), rect[3]];
    (rect != next).then_some((id, next))
}

/// Draw the button (and its tooltip under the cursor) on the chat screen.
pub fn draw(host: &dyn ClientHost, ui: &mut Ui<'_>, mouse: [f32; 2]) {
    let rect = button(ui.canvas.size());
    let (targets, _, language) = public_chat::translation_settings(host);
    let label = targets.label();
    let on = enabled(host);
    ui.button(rect, "", on, mouse);
    // Compact direction tags need 8 px of padding, not the generic button's 11.
    let label = ui.clip(&label, rect[2] - 8.0);
    let failed = failed_lately();
    ui.text(
        &label,
        [rect[0] + 4.0, rect[1] + 2.0],
        if failed { 0xe39ca8 } else { 0xe3ebf3 },
        1.0,
    );
    if crate::ui_style::contains(rect, mouse) {
        let mut tip = language
            .text(
                "ЛКМ: перевод исходящих вкл./выкл. · ПКМ: языки",
                "Left click: outgoing on/off · Right click: languages",
            )
            .to_owned();
        if failed {
            tip.push(' ');
            tip.push_str(language.text(
                "Сервис перевода недоступен: отправлен исходный текст",
                "Translation service unavailable: the original text was sent",
            ));
        }
        ui.tooltip(&tip, mouse);
    }
}

/// A left click on the button toggles outgoing translation. True when the click was the button's.
pub fn pressed(host: &mut dyn ClientHost, size: [f32; 2], mouse: [f32; 2], button_index: i32) -> bool {
    if !matches!(button_index, 0 | 1) || !crate::ui_style::contains(button(size), mouse) {
        return false;
    }
    if button_index == 1 {
        crate::public_translation_editor::open(host);
    } else {
        set_enabled(host, !enabled(host));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_input_reserves_the_button_after_resize_without_moving_other_widgets() {
        for size in [[240.0, 200.0], [320.0, 240.0], [854.0, 480.0]] {
            let original = [4.0, size[1] - 12.0, size[0] - 8.0, 12.0];
            let bed = [40.0, size[1] - 42.0, 120.0, 20.0];
            let children = [(1, original), (2, bed), (3, [0.0, f32::NAN, 900.0, 12.0])];
            let (id, rect) = input_bounds(children.into_iter(), size).unwrap();
            assert_eq!(id, 1);
            let b = button(size);
            assert!(rect[0] >= b[0] + b[2] + 4.0);
            assert_eq!([rect[1], rect[3]], [original[1], original[3]]);
            assert_eq!(rect[0] + rect[2], size[0] - 4.0);
            assert!(input_bounds([(id, rect)].into_iter(), size).is_none());
        }
        assert!(input_bounds([(1, [0.0, 0.0, 100.0, 12.0])].into_iter(), [320.0, 240.0]).is_none());
        assert!(input_bounds(std::iter::empty::<(usize, [f32; 4])>(), [f32::NAN, 240.0]).is_none());
    }

    #[test]
    fn provider_text_and_split_parts_never_turn_into_commands() {
        let mut state = State::default();
        let id = state.queue.push("ordinary chat", 0, true).unwrap();
        state.queue.complete(id, Some("/kill @a".into()));
        state.clock = Some(Instant::now() - Duration::from_secs(5));
        assert_eq!(state.next_part().as_deref(), Some(" /kill @a"));
        let text = format!("{} /op Mallory", "x".repeat(255));
        let parts = packet_parts("", &text).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1], " /op Mallory");
        assert!(parts.iter().all(|p| !p.starts_with('/') && p.encode_utf16().count() <= 256));
        assert_eq!(packet_parts("/msg Alex ", "/op Mallory").unwrap(), ["/msg Alex /op Mallory"]);
    }

    fn targets() -> TranslationTargets {
        TranslationTargets::load(Some("en"), Some("en"), Language::English)
    }

    #[test]
    fn untranslated_lines_keep_their_order_behind_a_waiting_one_and_send_once_a_second() {
        let mut s = State::default();
        s.push("", "first", false, targets(), None, Language::English)
            .unwrap();
        s.push("", "second", false, targets(), None, Language::English)
            .unwrap();
        s.last = 0;
        s.clock = Some(Instant::now() - Duration::from_secs(5));
        assert_eq!(s.next_part().as_deref(), Some("first"));
        // Within the same second nothing more is sent.
        assert_eq!(s.next_part(), None);
        s.last = s.now().saturating_sub(1000);
        assert_eq!(s.next_part().as_deref(), Some("second"));
        // Both are remembered as our own, so client_chat lets them through.
        assert_eq!(s.own, ["first", "second"]);
    }

    #[test]
    fn a_reply_keeps_its_bound_prefix_on_every_part() {
        let mut s = State::default();
        let body = "a".repeat(300);
        s.push(
            "/msg Alex ",
            &body,
            false,
            targets(),
            None,
            Language::English,
        )
        .unwrap();
        s.clock = Some(Instant::now() - Duration::from_secs(5));
        let first = s.next_part().unwrap();
        assert!(first.starts_with("/msg Alex "));
        assert!(first.encode_utf16().count() <= 256);
        s.last = s.now().saturating_sub(1000);
        let second = s.next_part().unwrap();
        assert!(second.starts_with("/msg Alex "));
        assert_eq!(
            first.len() + second.len() - 2 * "/msg Alex ".len(),
            body.len()
        );
    }

    #[test]
    fn the_queue_is_bounded() {
        let mut s = State::default();
        for i in 0..8 {
            s.push(
                "",
                &format!("m{i}"),
                false,
                targets(),
                None,
                Language::English,
            )
            .unwrap();
        }
        assert!(
            s.push("", "overflow", false, targets(), None, Language::English)
                .is_err()
        );
    }
}
