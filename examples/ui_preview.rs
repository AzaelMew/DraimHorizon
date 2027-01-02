//! Offline layout preview, not an in-game screenshot. Uses production geometry, labels,
//! palette and Lucide paths; system font metrics and compositing differ from Horizon.
//! Run: cargo run --locked --example ui_preview -- target/ui-preview
use claim_borders::{menu, task_text::Info, ui_style as style};
use claim_borders_relay_client::tasks::{
    Claim, ClaimState, Localized, Mode, MyState, Payout, Priority, Progress, Reward, RewardKind,
    Salary, Task, TaskState, Unit, View, Week,
};
use std::{fmt::Write as _, path::PathBuf, sync::Arc};

fn rect(svg: &mut String, r: [f32; 4], radius: f32, color: u32) {
    let [x, y, w, h] = r;
    write!(
        svg,
        "<rect x='{x}' y='{y}' width='{w}' height='{h}' rx='{radius}' fill='#{color:06x}'/>"
    )
    .unwrap();
}
fn text(svg: &mut String, at: [f32; 2], value: &str, color: u32) {
    let value = value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    write!(
        svg,
        "<text x='{}' y='{}' fill='#{color:06x}'>{value}</text>",
        at[0],
        at[1] + 7.5
    )
    .unwrap();
}
fn tasks(menu: &menu::Menu) -> Info {
    let enabled = menu.tab == menu::Tab::Tasks;
    let now = 1_798_800_000;
    let task = |id: &str, en: &str, ru: &str| Task {
        id: id.into(),
        title: Localized::new(&[("en", en), ("ru", ru)]),
        description: Localized::new(&[
            (
                "en",
                "Deliver to the main storage, second floor, left wall.",
            ),
            ("ru", "Отнести на главный склад, второй этаж, левая стена."),
        ]),
        state: TaskState::Active,
        my_state: MyState::Available,
        can_accept: true,
        mode: Mode::Shared,
        priority: Priority::High,
        due_at: Some(now + 187_200),
        progress: Progress {
            unit: Unit::Item,
            target: 5184,
            approved: 1728,
            remaining: 3456,
            ..Progress::default()
        },
        display: Some(("shulker".into(), 1728)),
        reward: Reward {
            kind: RewardKind::MarketHalf,
            market_share_bps: Some(5000),
            ..Reward::default()
        },
        ..Task::default()
    };
    let mut mine = task("42", "Gather sand", "Добыть песок");
    mine.my_state = MyState::Accepted;
    mine.can_accept = false;
    mine.progress.mine = 864;
    mine.progress.my_pending = 1728;
    mine.progress.pending_total = 1728;
    let mut done = task("40", "Harvest wheat", "Собрать пшеницу");
    done.state = TaskState::Completed;
    let week = Week {
        ends_at: now + 260_000,
        base: 500,
        bonus: 100,
        total: 600,
        unpriced: 1,
        ..Week::default()
    };
    Info {
        enabled,
        online: true,
        notify: true,
        now,
        view: Arc::new(View {
            linked: menu.task_page != usize::MAX,
            loaded: true,
            player: "MarlBerry".into(),
            pinned: Some("42".into()),
            tasks: vec![
                mine,
                task("43", "Build the east bridge", "Построить восточный мост"),
                task("44", "Patrol the border", "Патруль границы"),
                done,
            ],
            claims: vec![Claim {
                task_id: "42".into(),
                state: ClaimState::Partial,
                amount: 1728,
                approved_amount: Some(864),
                reason: "864 items confirmed".into(),
                ..Claim::default()
            }],
            salary: Some(Salary {
                current: week,
                previous: Some(Week {
                    payout: Payout::Due,
                    due: 600,
                    unpriced: 0,
                    ..week
                }),
            }),
            ..View::default()
        }),
    }
}
fn preview(menu: &menu::Menu, size: [f32; 2]) -> String {
    let [width, height] = size;
    let model = menu::ViewModel {
        language: menu.language,
        auto_eat: true,
        shulker_peek: true,
        auto_reconnect: true,
        show_invisible_entities: true,
        helpers: [false, false, true, false, true, true],
        navigation_status: menu
            .language
            .text(
                "Нет активной задачи · нажмите клавишу старта",
                "No task running · press the start key",
            )
            .into(),
        hotkeys: ["KEYPAD 1", "KEYPAD 2", "KEYPAD 3", "KEYPAD 4"].map(str::to_owned),
        tasks: tasks(menu),
        ..menu::ViewModel::default()
    };
    let pw = (width - 16.0).clamp(220.0, 720.0);
    let ph = (height - 16.0).clamp(200.0, 400.0);
    let x = (width - pw) * 0.5;
    let y = (height - ph) * 0.5;
    let rail = menu::rail_width(pw, ph);
    let accent = style::Accent::Mint.color();
    let mut svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='{}' viewBox='0 0 {width} {height}'><style>text{{font:8px 'DejaVu Sans',sans-serif}}</style>",
        width * 2.0,
        height * 2.0
    );
    rect(&mut svg, [0.0, 0.0, width, height], 0.0, 0x0b1118);
    rect(&mut svg, [x, y, pw, ph], 8.0, style::BORDER);
    rect(
        &mut svg,
        [x + 1.0, y + 1.0, pw - 2.0, ph - 2.0],
        7.0,
        style::BACKGROUND,
    );
    if rail > 0.0 {
        rect(
            &mut svg,
            [x + 4.0, y + 4.0, rail - 4.0, ph - 8.0],
            6.0,
            style::SURFACE,
        );
        text(&mut svg, [x + 10.0, y + 17.0], "DraimHorizon", style::TEXT);
        text(
            &mut svg,
            [x + 10.0, y + 30.0],
            menu.language.text("Инструменты клиента", "Client tools"),
            style::MUTED,
        );
    }
    for (index, widget) in menu.layout(&model, width, height).iter().enumerate() {
        let [x, y, w, h] = widget.rect;
        if widget.readout {
            rect(&mut svg, widget.rect, 3.0, style::SURFACE);
            svg.push_str("<g text-anchor='middle'>");
            text(
                &mut svg,
                [x + w * 0.5, y + (h - 8.0) * 0.5],
                &widget.text,
                style::TEXT,
            );
            svg.push_str("</g>");
            continue;
        }
        if widget.control.is_some() {
            rect(
                &mut svg,
                widget.rect,
                4.0,
                if widget.selected {
                    accent
                } else {
                    style::BORDER
                },
            );
            let base = style::mix(style::SURFACE, style::RAISED, 0.32);
            rect(
                &mut svg,
                [x + 0.75, y + 0.75, w - 1.5, h - 1.5],
                3.25,
                if widget.selected {
                    style::mix(base, accent, 0.10)
                } else {
                    base
                },
            );
            if widget.selected {
                rect(
                    &mut svg,
                    [x + 1.0, y + 4.0, 2.0, (h - 8.0).max(2.0)],
                    1.0,
                    accent,
                );
            }
        }
        let mut label = widget.text.as_str();
        let mut left = x + 4.0;
        let mut room = w - 8.0;
        if label == "DraimHorizon" {
            label = menu.tab.label(menu.language);
        }
        if let Some((name, on)) = style::switch_label(label).filter(|_| w >= 120.0) {
            label = name;
            room = w - if w >= 180.0 { 76.0 } else { 48.0 };
            let ty = y + (h - 12.0) * 0.5;
            rect(
                &mut svg,
                [x + w - 32.0, ty, 24.0, 12.0],
                6.0,
                if on { accent } else { 0x3a4757 },
            );
            rect(
                &mut svg,
                [x + w - if on { 18.0 } else { 30.0 }, ty + 2.0, 8.0, 8.0],
                4.0,
                if on { 0xf2f7fb } else { 0x93a1b1 },
            );
            if w >= 180.0 {
                let state = if on {
                    menu.language.text("Вкл", "On")
                } else {
                    menu.language.text("Выкл", "Off")
                };
                write!(svg, "<g text-anchor='end'>").unwrap();
                text(
                    &mut svg,
                    [x + w - 40.0, y + (h - 8.0) * 0.5],
                    state,
                    style::MUTED,
                );
                svg.push_str("</g>");
            }
        } else if widget.control.is_some()
            && let Some(icon) = style::icon_for(label)
        {
            // The preview shares the official Lucide paths, not approximate glyphs.
            if w > label.chars().count() as f32 * 5.0 + 24.0 {
                write!(svg, "<g transform='translate({}, {}) scale(0.8333)' stroke='#{accent:06x}' stroke-width='1.04' stroke-linecap='round'>", x + 6.0, y + (h - 10.0) * 0.5).unwrap();
                for [x1, y1, x2, y2] in style::strokes(icon) {
                    write!(svg, "<path d='M{x1} {y1} L{x2} {y2}'/>").unwrap();
                }
                svg.push_str("</g>");
                left += 17.0;
                room -= 17.0;
            }
        }
        write!(svg, "<clipPath id='c{index}'><rect x='{left}' y='{y}' width='{}' height='{h}'/></clipPath><g clip-path='url(#c{index})'>", room.max(0.0)).unwrap();
        text(
            &mut svg,
            [left, y + (h - 8.0) * 0.5],
            label,
            if widget.muted {
                style::MUTED
            } else {
                style::TEXT
            },
        );
        svg.push_str("</g>");
    }
    svg.push_str("</svg>");
    svg
}
fn main() -> std::io::Result<()> {
    let root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "target/ui-preview".into());
    std::fs::create_dir_all(&root)?;
    for (locale, language) in [
        ("ru", menu::Language::Russian),
        ("en", menu::Language::English),
    ] {
        for (name, tab, section, experimental_section, size) in [
            (
                "mining-wide",
                menu::Tab::Baritone,
                0,
                menu::ExperimentalSection::Baritone,
                [800.0, 500.0],
            ),
            (
                "mining-compact",
                menu::Tab::Baritone,
                0,
                menu::ExperimentalSection::Baritone,
                [240.0, 216.0],
            ),
            (
                "players",
                menu::Tab::Settings,
                5,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "overlay",
                menu::Tab::Settings,
                6,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "general",
                menu::Tab::Settings,
                0,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "chat",
                menu::Tab::Settings,
                3,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "claims-storage",
                menu::Tab::Claims,
                0,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "claims-storage-compact",
                menu::Tab::Claims,
                0,
                menu::ExperimentalSection::Ores,
                [360.0, 280.0],
            ),
            (
                "claims-storage-minimum",
                menu::Tab::Claims,
                0,
                menu::ExperimentalSection::Ores,
                [240.0, 216.0],
            ),
            (
                "qol-survival",
                menu::Tab::Helpers,
                0,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "qol-gear",
                menu::Tab::Helpers,
                0,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "qol-controls",
                menu::Tab::Helpers,
                0,
                menu::ExperimentalSection::Ores,
                [800.0, 500.0],
            ),
            (
                "experiments-automation",
                menu::Tab::Experimental,
                0,
                menu::ExperimentalSection::Baritone,
                [800.0, 500.0],
            ),
            (
                "experiments-automation-compact",
                menu::Tab::Experimental,
                0,
                menu::ExperimentalSection::Baritone,
                [360.0, 280.0],
            ),
            (
                "experiments-automation-minimum",
                menu::Tab::Experimental,
                0,
                menu::ExperimentalSection::Baritone,
                [240.0, 216.0],
            ),
            (
                "qol-survival-compact",
                menu::Tab::Helpers,
                0,
                menu::ExperimentalSection::Ores,
                [360.0, 280.0],
            ),
            (
                "qol-gear-minimum",
                menu::Tab::Helpers,
                0,
                menu::ExperimentalSection::Ores,
                [240.0, 216.0],
            ),
            (
                "compact",
                menu::Tab::Settings,
                3,
                menu::ExperimentalSection::Ores,
                [240.0, 216.0],
            ),
        ] {
            let mut menu = menu::Menu::default();
            menu.language = language;
            menu.tab = tab;
            menu.settings_section = section;
            menu.experimental_section = experimental_section;
            if name.starts_with("claims-storage") {
                menu.claims_section = menu::ClaimsSection::Storage;
            }
            if let Some(category) = name.strip_prefix("qol-") {
                menu.helper_category = if category.starts_with("gear") {
                    menu::HelperCategory::Gear
                } else if category.starts_with("controls") {
                    menu::HelperCategory::Controls
                } else {
                    menu::HelperCategory::Survival
                };
            }
            if name.starts_with("mining-") {
                menu.baritone_section = menu::BaritoneSection::Mining;
            }
            let file = root.join(format!("{name}-{locale}.svg"));
            std::fs::write(&file, preview(&menu, size))?;
            println!("{}", file.display());
        }
        for (view, size) in [("", [800.0, 500.0]), ("-minimum", [240.0, 216.0])] {
            for name in ["link", "list", "detail", "submit", "salary", "account"] {
                let mut menu = menu::Menu::default();
                menu.language = language;
                menu.tab = menu::Tab::Tasks;
                match name {
                    "link" => menu.task_page = usize::MAX,
                    "salary" => menu.task_section = menu::TaskSection::Salary,
                    "account" => menu.task_section = menu::TaskSection::Account,
                    "detail" | "submit" => {
                        menu.task_open = Some("42".into());
                        menu.task_form = name == "submit";
                        menu.task_amount = "1728".into();
                    }
                    _ => {}
                }
                let file = root.join(format!("tasks-{name}{view}-{locale}.svg"));
                std::fs::write(&file, preview(&menu, size))?;
                println!("{}", file.display());
            }
        }
    }
    Ok(())
}
