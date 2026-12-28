// KomiTools: a "DraimHorizon (J)" button on the title screen, under Options... and Quit Game.
// The button only asks: the game-side frame hook (`menu-frame`) opens the mod menu on the next
// frame, where it has the game.
use mod_api::client::widgets::Button;
use mod_api::{ScreenInitPostEvent, Text};
use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Whether the button was pressed since the last call.
pub fn take() -> bool {
    REQUESTED.swap(false, Ordering::Relaxed)
}

/// `screen_init_post`: on the title screen, the button under the Options... / Quit Game row,
/// as wide as Singleplayer.
pub fn mount(event: &mut ScreenInitPostEvent<'_>) {
    if event.screen.id != "title" {
        return;
    }
    let rect_of = |key: &str| {
        let label = Text::translate(key, vec![]);
        event
            .widgets
            .children()
            .iter()
            .find(|child| child.label.as_ref() == Some(&label))
            .map(|child| child.rect)
    };
    let (Some(single), Some(options)) = (rect_of("menu.singleplayer"), rect_of("menu.options"))
    else {
        return;
    };
    let rect = [single[0], options[1] + 24.0, single[2], 20.0];
    event.widgets.add_button(Button::new(
        rect,
        Text::literal("DraimHorizon (J)"),
        |_, _| REQUESTED.store(true, Ordering::Relaxed),
    ));
}
