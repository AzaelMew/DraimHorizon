//! Translation preferences on a public child screen; the game preserves the chat input parent.
use crate::{
    language::Language,
    outgoing::{TranslationControl, TranslationScreen},
    public_chat, public_chat_view,
    ui_canvas::Ui,
    ui_style::{self as style, Icon},
};
use mod_api::{ClientHost, DrawContext, ScreenView};
use std::sync::Mutex;

const ID: &str = "draimhorizon";

struct Editor {
    menu: TranslationScreen,
    scope: Option<String>,
    language: Language,
    error: bool,
}

impl Editor {
    fn current(&self, enabled: bool, scope: &Option<String>) -> bool {
        enabled && self.scope == *scope
    }
}

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);

fn editor<T>(f: impl FnOnce(&mut Option<Editor>) -> T) -> T {
    f(&mut EDITOR.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn reset() {
    editor(|e| *e = None);
}

pub fn is_open() -> bool {
    editor(|e| e.is_some())
}

pub fn open(host: &mut dyn ClientHost) {
    if !host.on(ID) {
        return;
    }
    let (targets, _, language) = public_chat::translation_settings(&*host);
    let scope = public_chat::session_scope(&*host);
    // Opening fires screen callbacks. Never keep our lock across that call.
    if host.mod_screen_open_child(ID) {
        editor(|e| {
            *e = Some(Editor {
                menu: TranslationScreen::new(targets),
                scope,
                language,
                error: false,
            });
        });
    }
}

pub fn tick(host: &mut dyn ClientHost) {
    let scope = public_chat::session_scope(&*host);
    let enabled = host.on(ID);
    let shown = host.mod_screen() == Some(ID);
    let invalid = editor(|e| e.as_ref().is_some_and(|e| !e.current(enabled, &scope)));
    if invalid || !shown {
        let owned = editor(|e| e.take().is_some());
        if invalid && shown && owned {
            host.mod_screen_close(ID);
        }
    }
}

pub fn closing(screen: &ScreenView<'_>) {
    if screen.mod_screen == Some(ID) {
        reset();
    }
}

pub fn draw(host: &dyn ClientHost, screen: &ScreenView<'_>, draw: &mut dyn DrawContext) -> bool {
    if screen.mod_screen != Some(ID) || !host.on(ID) || !editor(|e| e.is_some()) {
        return false;
    }
    let scope = public_chat::session_scope(host);
    public_chat_view::draw_on_screen(host, draw, |_, ui| {
        editor(|e| {
            if let Some(e) = e.as_ref().filter(|e| e.current(true, &scope)) {
                paint(e, ui, screen.mouse);
            }
        });
    });
    true
}

fn paint(e: &Editor, ui: &mut Ui<'_>, mouse: [f32; 2]) {
    let size = ui.canvas.size();
    let chrome = e.menu.chrome(size, e.language);
    ui.rect([0.0, 0.0, size[0], size[1]], 0xb0080d14);
    ui.fill(chrome.panel, 0xf2111520);
    let [x, y, w, h] = chrome.panel;
    ui.text(
        e.language.text("Языки перевода", "Translation languages"),
        [x + 12.0, y + 8.0],
        style::TEXT,
        1.0,
    );
    for (at, text) in chrome.headings {
        ui.text(&ui.clip(&text, w - 24.0), at, style::MUTED, 1.0);
    }
    for arrow in chrome.arrows {
        ui.icon(Icon::Next, arrow, style::MUTED);
    }
    let mut tooltip = None;
    for widget in e.menu.layout(size, e.language) {
        if let TranslationControl::Field(field) = widget.control {
            ui.button(widget.rect, "", widget.selected, mouse);
            let [x, y, w, h] = widget.rect;
            let (heading, value) = widget.text.split_once('\n').unwrap_or(("", ""));
            ui.text(
                &ui.clip(heading, w - 14.0),
                [x + 7.0, y + if h < 30.0 { 4.0 } else { 6.0 }],
                style::MUTED,
                1.0,
            );
            ui.text(
                &ui.clip(value, w - 14.0),
                [x + 7.0, y + if h < 30.0 { 15.0 } else { 18.0 }],
                style::TEXT,
                1.0,
            );
            if style::contains(widget.rect, mouse) {
                tooltip = Some(field.hint(e.language));
            }
        } else if matches!(widget.control, TranslationControl::Previous | TranslationControl::Next) {
            ui.button(widget.rect, "", false, mouse);
            let [x, y, w, h] = widget.rect;
            ui.icon(
                if widget.control == TranslationControl::Previous { Icon::Back } else { Icon::Next },
                [x + (w - 10.0) * 0.5, y + (h - 10.0) * 0.5, 10.0, 10.0],
                style::TEXT,
            );
        } else {
            ui.button(widget.rect, &widget.text, widget.selected, mouse);
        }
    }
    if let Some((rect, label)) = e.menu.page_label(size) {
        ui.text(
            &label,
            [rect[0] + (rect[2] - ui.width(&label)) * 0.5, rect[1] + (rect[3] - 8.0) * 0.5],
            style::MUTED,
            1.0,
        );
    }
    if e.error {
        let text = e.language.text(
            "Не удалось сохранить. Выбор остался в меню.",
            "Could not save. Your selections are retained.",
        );
        ui.text(
            &ui.clip(text, w - 24.0),
            [x + 12.0, y + h + 6.0],
            style::BAD,
            1.0,
        );
    }
    if let Some(tip) = tooltip {
        ui.tooltip(tip, mouse);
    }
}

pub fn pressed(host: &mut dyn ClientHost, screen: &ScreenView<'_>, button: i32) -> bool {
    if screen.mod_screen != Some(ID) || !editor(|e| e.is_some()) {
        return false;
    }
    let scope = public_chat::session_scope(&*host);
    let enabled = host.on(ID);
    let size = [screen.rect[2], screen.rect[3]];
    let action = editor(|e| {
        let e = e.as_mut().filter(|e| e.current(enabled, &scope))?;
        if button != 0 {
            return None;
        }
        let action = e.menu.hit(size, e.language, screen.mouse)?;
        if matches!(action, TranslationControl::Save | TranslationControl::Cancel) {
            Some((action, e.menu.draft))
        } else {
            e.menu.apply(action, size);
            e.error = false;
            None
        }
    });
    if let Some((action, draft)) = action {
        if action == TranslationControl::Save {
            let data = crate::data_storage::settings_data_dir(|| {
                host.instance_dir().join("sunrise-mods/.sunrise-mod-data").join(ID)
            });
            if draft.save(&data.join("translation_preferences")).is_err() {
                editor(|e| {
                    if let Some(e) = e {
                        e.error = true;
                    }
                });
                return true;
            }
            public_chat::reload_settings();
        }
        reset();
        host.mod_screen_close(ID);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outgoing::TranslationTargets;

    #[test]
    fn changing_account_server_or_enable_state_invalidates_an_unsaved_draft() {
        let e = Editor {
            menu: TranslationScreen::new(TranslationTargets::load(None, None, Language::English)),
            scope: Some("server-a#account-a".into()),
            language: Language::English,
            error: false,
        };
        assert!(e.current(true, &Some("server-a#account-a".into())));
        assert!(!e.current(false, &e.scope));
        assert!(!e.current(true, &Some("server-b#account-a".into())));
        assert!(!e.current(true, &Some("server-a#account-b".into())));
        assert!(!e.current(true, &None));
    }
}
