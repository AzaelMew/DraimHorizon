use claim_borders_relay_client::{
    task_client::Command,
    tasks::{
        AMOUNT_LIMIT, Claim, ClaimState, Mode, NOTE_LIMIT, Payout, Priority, Reward, RewardKind,
        SECONDS_LIMIT, Salary, Task, Unit, View, Week,
    },
    translation::Language,
};
use std::sync::Arc;

const CLAIM_LINES: usize = 5;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub enabled: bool,
    pub online: bool,
    pub notify: bool,
    pub now: i64,
    pub view: Arc<View>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Warn,
    Bad,
}

pub fn span(language: Language, seconds: i64) -> String {
    let minutes = seconds.max(0) / 60;
    let (d, h, m) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let [day, hour, minute] = match language {
        Language::Russian => ["д", "ч", "мин"],
        Language::English => ["d", "h", "min"],
    };
    match (d, h, m) {
        (0, 0, 0) => format!("<1 {minute}"),
        (0, 0, m) => format!("{m} {minute}"),
        (0, h, 0) => format!("{h} {hour}"),
        (0, h, m) => format!("{h} {hour} {m} {minute}"),
        (d, 0, _) => format!("{d} {day}"),
        (d, h, _) => format!("{d} {day} {h} {hour}"),
    }
}
pub fn quantity(language: Language, unit: Unit, value: u64) -> String {
    match unit {
        Unit::Second if value == 0 => "0".into(),
        Unit::Second if value < 60 => format!("{value} {}", language.text("с", "s")),
        Unit::Second => span(language, value.min(i64::MAX as u64) as i64),
        _ => value.to_string(),
    }
}
fn unit_name(language: Language, unit: &str) -> &str {
    match unit {
        "shulker" => language.text("шалкер", "shulker"),
        "stack" => language.text("стак", "stack"),
        "chest" => language.text("сундук", "chest"),
        _ => unit,
    }
}
fn in_units(value: u64, per: u64) -> String {
    if value.is_multiple_of(per) {
        (value / per).to_string()
    } else {
        format!("{:.1}", value as f64 / per as f64)
    }
}
pub fn due(language: Language, now: i64, at: i64) -> (String, Tone) {
    let left = at - now;
    if left < 0 {
        return (
            format!(
                "{} {}",
                language.text("просрочено на", "overdue by"),
                span(language, -left)
            ),
            Tone::Bad,
        );
    }
    let tone = if left < 86_400 {
        Tone::Warn
    } else {
        Tone::Plain
    };
    (span(language, left), tone)
}
pub fn title(language: Language, task: &Task) -> String {
    let title = task.title.get(language);
    if title.is_empty() {
        format!("{} {}", language.text("Задание", "Task"), task.id)
    } else {
        title.replace('\n', " ")
    }
}
pub fn row(language: Language, info: &Info, task: &Task) -> String {
    use claim_borders_relay_client::tasks::{MyState, TaskState};
    let state = if info.view.sending.contains(&task.id) {
        language.text("отправляется", "sending").to_owned()
    } else if task.state == TaskState::Completed {
        language.text("завершено", "completed").to_owned()
    } else if task.state == TaskState::Cancelled {
        language.text("отменено", "cancelled").to_owned()
    } else if task.working() {
        format!(
            "{} · {}/{}",
            language.text("моё", "mine"),
            quantity(language, task.progress.unit, task.progress.approved),
            quantity(language, task.progress.unit, task.progress.target)
        )
    } else if task.my_state == MyState::Done {
        language.text("сделано", "done").to_owned()
    } else if task.acceptable() {
        language.text("можно взять", "available").to_owned()
    } else {
        language.text("закрыто для вас", "closed to you").to_owned()
    };
    format!("{} · {state}", title(language, task))
}
fn reward(language: Language, reward: &Reward) -> String {
    let coins = language.text("монет", "coins");
    match reward.kind {
        RewardKind::MarketHalf => {
            let share = in_units(reward.market_share_bps.unwrap_or_default(), 100);
            let price = reward.market_coins_per_item.map_or_else(
                || {
                    language
                        .text("цена ещё не назначена", "price not set yet")
                        .into()
                },
                |price| {
                    format!(
                        "{} {price}",
                        language.text("сейчас за штуку", "now per item")
                    )
                },
            );
            format!(
                "{share}% {} ({price})",
                language.text("рыночной цены", "of the market price")
            )
        }
        RewardKind::FixedPool => format!(
            "{} {coins} {}",
            reward.pool_coins.unwrap_or_default(),
            language.text("на всех участников", "shared by all contributors")
        ),
        RewardKind::Hourly => format!(
            "{} {coins} {}",
            reward.hourly_coins.unwrap_or_default(),
            language.text("в час", "per hour")
        ),
        RewardKind::Unpaid => language.text("без оплаты", "unpaid").into(),
        RewardKind::Unknown => language.text("см. Discord", "see Discord").into(),
    }
}
fn claim_line(language: Language, unit: Unit, claim: &Claim) -> String {
    let amount = quantity(language, unit, claim.amount);
    let approved = quantity(language, unit, claim.approved_amount.unwrap_or_default());
    let time = |seconds: Option<u64>| {
        seconds.map_or(String::new(), |s| {
            format!(" · {}", quantity(language, Unit::Second, s))
        })
    };
    let state = match claim.state {
        ClaimState::Pending => format!(
            "{amount}{} · {}",
            time(claim.worked_seconds),
            language.text("на проверке", "under review")
        ),
        ClaimState::Approved => format!(
            "{amount}{} · {}",
            time(claim.approved_worked_seconds),
            language.text("принято", "approved")
        ),
        ClaimState::Partial => format!(
            "{} {approved}{} {} {amount}",
            language.text("принято", "approved"),
            time(claim.approved_worked_seconds),
            language.text("из", "of")
        ),
        ClaimState::Rejected => {
            format!("{amount} · {}", language.text("отклонено", "rejected"))
        }
        ClaimState::Unknown => amount,
    };
    let reason = if claim.reason.is_empty() {
        String::new()
    } else {
        format!(" ({})", claim.reason)
    };
    format!("{}: {state}{reason}", language.text("Сдано", "Submitted"))
}
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(8);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut length = 0;
        for word in paragraph.split_whitespace() {
            let mut word: Vec<char> = word.chars().collect();
            if length > 0 && length + 1 + word.len() > columns {
                lines.push(std::mem::take(&mut line));
                length = 0;
            }
            while word.len() > columns {
                lines.push(word.drain(..columns).collect());
            }
            if length > 0 {
                line.push(' ');
                length += 1;
            }
            length += word.len();
            line.extend(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines
}
pub fn details(language: Language, info: &Info, task: &Task, columns: usize) -> Vec<String> {
    let p = &task.progress;
    let show = |value| quantity(language, p.unit, value);
    let mut parts = vec![
        title(language, task),
        task.description.get(language).to_owned(),
    ];
    let mut progress = format!(
        "{}: {} / {}",
        language.text("Готово", "Progress"),
        show(p.approved),
        show(p.target)
    );
    if let Some((unit, per)) = &task.display {
        progress += &format!(
            " ({} / {} {})",
            in_units(p.approved, *per),
            in_units(p.target, *per),
            unit_name(language, unit)
        );
    }
    parts.push(progress);
    if p.pending_total > 0 {
        parts.push(format!(
            "{}: {} ({}: {})",
            language.text("На проверке", "Under review"),
            show(p.pending_total),
            language.text("ваше", "yours"),
            show(p.my_pending)
        ));
    }
    if p.mine > 0 && task.mode == Mode::Shared {
        parts.push(format!(
            "{}: {}",
            language.text("Ваш вклад", "Your share"),
            show(p.mine)
        ));
    }
    if let Some(at) = task.due_at
        && task.live()
    {
        parts.push(format!(
            "{}: {}",
            language.text("Срок", "Due"),
            due(language, info.now, at).0
        ));
    }
    let mut traits = vec![match task.priority {
        Priority::Low => language.text("низкий", "low"),
        Priority::Medium | Priority::Unknown => language.text("обычный", "medium"),
        Priority::High => language.text("высокий", "high"),
        Priority::Urgent => language.text("срочно", "urgent"),
    }];
    match task.mode {
        Mode::Shared => traits.push(language.text("общая цель", "shared goal")),
        Mode::Individual => traits.push(language.text("один исполнитель", "one worker")),
        Mode::PerPerson => traits.push(language.text("цель на каждого", "goal per person")),
        Mode::Unknown => {}
    }
    if task.mandatory {
        traits.push(language.text("обязательное", "mandatory"));
    }
    parts.push(format!(
        "{}: {}",
        language.text("Приоритет", "Priority"),
        traits.join(" · ")
    ));
    parts.push(format!(
        "{}: {}",
        language.text("Награда", "Reward"),
        reward(language, &task.reward)
    ));
    parts.extend(
        info.view
            .claims
            .iter()
            .filter(|claim| claim.task_id == task.id)
            .take(CLAIM_LINES)
            .map(|claim| claim_line(language, p.unit, claim)),
    );
    parts.iter().flat_map(|part| wrap(part, columns)).collect()
}
fn week(language: Language, now: i64, week: &Week, current: bool) -> Vec<String> {
    let mut lines = vec![
        if current {
            format!(
                "{} {}",
                language.text("Эта неделя, до конца", "This week, ends in"),
                span(language, week.ends_at - now)
            )
        } else {
            language.text("Прошлая неделя", "Last week").to_owned()
        },
        format!(
            "{}: {} + {} {} = {}",
            language.text("Ставка", "Base"),
            week.base,
            week.bonus,
            language.text("за задания", "for tasks"),
            week.total
        ),
    ];
    if week.unpriced > 0 {
        lines.push(format!(
            "{}: {}",
            language.text("Сдач без цены", "Claims without a price"),
            week.unpriced
        ));
    }
    if !current {
        lines.push(match week.payout {
            Payout::Paid => format!("{}: {}", language.text("Выплачено", "Paid"), week.paid),
            _ => format!(
                "{}: {} · {}: {}",
                language.text("К выплате", "Due"),
                week.due,
                language.text("выплачено", "paid"),
                week.paid
            ),
        });
    }
    lines
}
pub fn salary(language: Language, now: i64, salary: Option<&Salary>) -> Vec<String> {
    let Some(salary) = salary else {
        return vec![language.text("Данных пока нет", "No data yet").to_owned()];
    };
    let mut lines = week(language, now, &salary.current, true);
    if let Some(previous) = &salary.previous {
        lines.extend(week(language, now, previous, false));
    }
    lines.push(
        language
            .text(
                "В монетах; на проверке не считается",
                "In coins; work under review is not counted",
            )
            .to_owned(),
    );
    lines
}
pub fn status(language: Language, info: &Info) -> String {
    let view = &info.view;
    if !info.online {
        String::new()
    } else if view.linking {
        language.text("Привязка…", "Linking…").to_owned()
    } else if let Some(message) = &view.message {
        message.text(language)
    } else if !view.sending.is_empty() {
        language.text("Отправка…", "Sending…").to_owned()
    } else if view.linked && (view.stale || !view.loaded) {
        language.text("Обновление…", "Updating…").to_owned()
    } else {
        String::new()
    }
}
pub fn parse_amount(text: &str) -> Option<u64> {
    text.trim()
        .parse()
        .ok()
        .filter(|n| (1..=AMOUNT_LIMIT).contains(n))
}
pub fn parse_duration(text: &str) -> Option<u64> {
    let text = text.trim();
    let seconds = match text.split_once(':') {
        Some((minutes, seconds)) => {
            let seconds: u64 = seconds.parse().ok().filter(|s| *s < 60)?;
            minutes.parse::<u64>().ok()?.checked_mul(60)? + seconds
        }
        None => text.parse::<u64>().ok()?.checked_mul(60)?,
    };
    (1..=SECONDS_LIMIT).contains(&seconds).then_some(seconds)
}
pub fn submission(
    language: Language,
    task: &Task,
    amount: &str,
    worked: &str,
    note: &str,
) -> Result<Command, String> {
    let bad_time = || {
        language
            .text(
                "Время: минуты или мин:сек, до 24 часов",
                "Time: minutes or min:sec, up to 24 hours",
            )
            .to_owned()
    };
    let amount = if task.progress.unit == Unit::Second {
        parse_duration(amount).ok_or_else(bad_time)?
    } else {
        parse_amount(amount).ok_or_else(|| {
            language
                .text("Введите количество", "Enter the amount")
                .to_owned()
        })?
    };
    if amount > task.progress.remaining {
        return Err(format!(
            "{}: {}",
            language.text("Слишком много. Осталось", "Too much. Remaining"),
            quantity(language, task.progress.unit, task.progress.remaining)
        ));
    }
    Ok(Command::Submit {
        task: task.id.clone(),
        amount,
        worked_seconds: if task.requires_worked_seconds {
            Some(parse_duration(worked).ok_or_else(bad_time)?)
        } else {
            None
        },
        note: note.chars().take(NOTE_LIMIT).collect(),
    })
}
pub fn add_unit(language: Language, task: &Task) -> Option<String> {
    let (unit, _) = task.display.as_ref()?;
    (task.progress.unit == Unit::Item).then(|| format!("+1 {}", unit_name(language, unit)))
}
pub fn form_hint(language: Language, task: &Task, amount: &str) -> String {
    let mut hint = format!(
        "{}: {}",
        language.text("Осталось", "Remaining"),
        quantity(language, task.progress.unit, task.progress.remaining)
    );
    if let (Some((unit, per)), Some(amount)) = (&task.display, parse_amount(amount))
        && task.progress.unit == Unit::Item
    {
        hint += &format!(
            " · {amount} = {} {}",
            in_units(amount, *per),
            unit_name(language, unit)
        );
    }
    hint
}
pub fn hud(language: Language, now: i64, task: &Task) -> Vec<(String, String, Tone)> {
    let p = &task.progress;
    let show = |value| quantity(language, p.unit, value);
    let mut rows = vec![(
        language.text("Готово", "Progress").to_owned(),
        format!("{} / {}", show(p.approved), show(p.target)),
        if p.remaining == 0 {
            Tone::Good
        } else {
            Tone::Plain
        },
    )];
    if p.my_pending > 0 {
        rows.push((
            language.text("Моё на проверке", "My review").to_owned(),
            show(p.my_pending),
            Tone::Plain,
        ));
    }
    if let Some(at) = task.due_at {
        let (text, tone) = due(language, now, at);
        rows.push((language.text("Срок", "Due").to_owned(), text, tone));
    }
    rows
}
pub fn news(language: Language, tasks: &[Task]) -> Vec<String> {
    const SHOWN: usize = 3;
    let mut lines: Vec<_> = tasks
        .iter()
        .take(SHOWN)
        .map(|task| {
            format!(
                "[{}] {}: {}",
                language.text("Задания", "Tasks"),
                if task.mandatory {
                    language.text("новое обязательное", "new mandatory task")
                } else {
                    language.text("новое", "new task")
                },
                title(language, task)
            )
        })
        .collect();
    if tasks.len() > SHOWN {
        lines.push(format!(
            "[{}] {}: {}",
            language.text("Задания", "Tasks"),
            language.text("ещё новых", "more new tasks"),
            tasks.len() - SHOWN
        ));
    }
    lines
}

#[cfg(test)]
pub(crate) mod sample {
    use super::*;
    use claim_borders_relay_client::tasks::{Localized, MyState, Progress, TaskState};
    pub fn task(id: &str) -> Task {
        Task {
            id: id.into(),
            revision: 1,
            title: Localized::new(&[("en", "Gather sand"), ("ru", "Добыть песок")]),
            description: Localized::new(&[
                (
                    "en",
                    "Deliver to the main storage, second floor, left wall.",
                ),
                ("ru", "Отнести на главный склад, второй этаж, левая стена."),
            ]),
            state: TaskState::Active,
            my_state: MyState::Accepted,
            mode: Mode::Shared,
            priority: Priority::High,
            due_at: Some(1_000_000 + 187_200),
            progress: Progress {
                unit: Unit::Item,
                target: 5184,
                approved: 1728,
                mine: 864,
                my_pending: 1728,
                remaining: 3456,
                pending_total: 1728,
            },
            display: Some(("shulker".into(), 1728)),
            reward: Reward {
                kind: RewardKind::MarketHalf,
                market_share_bps: Some(5000),
                ..Reward::default()
            },
            ..Task::default()
        }
    }
    pub fn info(tasks: Vec<Task>) -> Info {
        let week = Week {
            ends_at: 1_000_000 + 90_000,
            base: 500,
            bonus: 100,
            total: 600,
            unpriced: 1,
            payout: Payout::Accruing,
            ..Week::default()
        };
        Info {
            enabled: true,
            online: true,
            notify: true,
            now: 1_000_000,
            view: Arc::new(View {
                linked: true,
                loaded: true,
                player: "MarlBerry".into(),
                tasks,
                salary: Some(Salary {
                    current: week,
                    previous: Some(Week {
                        payout: Payout::Due,
                        due: 600,
                        unpriced: 0,
                        ..week
                    }),
                }),
                claims: vec![Claim {
                    id: "cl9".into(),
                    task_id: "42".into(),
                    state: ClaimState::Pending,
                    amount: 1728,
                    ..Claim::default()
                }],
                ..View::default()
            }),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{sample::*, *};
    use Language::{English, Russian};
    #[test]
    fn spans_and_quantities_read_naturally() {
        for (seconds, text) in [
            (0, "<1 min"),
            (59, "<1 min"),
            (720, "12 min"),
            (3600, "1 h"),
            (3900, "1 h 5 min"),
            (86_400, "1 d"),
            (187_200, "2 d 4 h"),
        ] {
            assert_eq!(span(English, seconds), text);
        }
        assert_eq!(quantity(English, Unit::Second, 0), "0");
        assert_eq!(quantity(English, Unit::Second, 45), "45 s");
        assert_eq!(quantity(Russian, Unit::Second, 5400), "1 ч 30 мин");
        assert_eq!(quantity(English, Unit::Item, 5184), "5184");
        assert_eq!(due(English, 100, 40).1, Tone::Bad);
        assert_eq!(due(English, 0, 3600), ("1 h".into(), Tone::Warn));
    }
    #[test]
    fn durations_take_minutes_or_minutes_and_seconds() {
        assert_eq!(parse_duration("30"), Some(1800));
        assert_eq!(parse_duration("1:30"), Some(90));
        assert_eq!(parse_duration("1440"), Some(86_400));
        for bad in [
            "",
            "0",
            "0:00",
            "1441",
            "1:60",
            "a",
            ":",
            "99999999999999999999",
        ] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(parse_amount("999999999"), Some(999_999_999));
        assert_eq!(parse_amount("1000000000"), None);
        assert_eq!(parse_amount("0"), None);
    }
    #[test]
    fn a_submission_carries_time_only_when_the_task_asks_for_it() {
        let mut item = task("42");
        assert_eq!(
            submission(English, &item, "64", "30", "ok"),
            Ok(Command::Submit {
                task: "42".into(),
                amount: 64,
                worked_seconds: None,
                note: "ok".into()
            })
        );
        assert_eq!(
            submission(English, &item, "3457", "", ""),
            Err("Too much. Remaining: 3456".into())
        );
        item.requires_worked_seconds = true;
        assert!(submission(English, &item, "64", "", "").is_err());
        assert!(matches!(
            submission(English, &item, "64", "30", ""),
            Ok(Command::Submit {
                worked_seconds: Some(1800),
                ..
            })
        ));
        item.requires_worked_seconds = false;
        item.progress.unit = Unit::Second;
        assert!(matches!(
            submission(English, &item, "10", "", ""),
            Ok(Command::Submit {
                amount: 600,
                worked_seconds: None,
                ..
            })
        ));
    }
    #[test]
    fn wrapping_keeps_every_word_within_the_width() {
        let text = "Deliver to the main storage\nsecond floor abcdefghijklmnopqrstuvwxyz end";
        let lines = wrap(text, 10);
        assert!(lines.iter().all(|l| (1..=10).contains(&l.chars().count())));
        assert_eq!(
            lines.concat().replace(' ', ""),
            text.replace([' ', '\n'], "")
        );
        assert!(wrap("  \n ", 10).is_empty());
    }
    #[test]
    fn details_salary_and_hud_show_the_server_numbers() {
        let mut one = task("42");
        let info = info(vec![one.clone()]);
        let lines = details(English, &info, &one, 80);
        for expected in [
            "Gather sand",
            "Progress: 1728 / 5184 (1 / 3 shulker)",
            "Under review: 1728 (yours: 1728)",
            "Your share: 864",
            "Due: 2 d 4 h",
            "Priority: high · shared goal",
            "Reward: 50% of the market price (price not set yet)",
            "Submitted: 1728 · under review",
        ] {
            assert!(lines.iter().any(|l| l == expected), "{expected}: {lines:?}");
        }
        let pay = salary(English, info.now, info.view.salary.as_ref());
        assert_eq!(pay[0], "This week, ends in 1 d 1 h");
        assert_eq!(pay[1], "Base: 500 + 100 for tasks = 600");
        assert!(pay.contains(&"Due: 600 · paid: 0".to_owned()));
        assert_eq!(hud(English, info.now, &one).len(), 3);
        assert_eq!(hud(English, info.now, &one)[0].1, "1728 / 5184");
        one.title = Default::default();
        assert_eq!(title(English, &one), "Task 42");
    }
    #[test]
    fn many_new_tasks_make_a_short_notice() {
        let tasks: Vec<_> = (0..5).map(|i| task(&i.to_string())).collect();
        let lines = news(English, &tasks);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0], "[Tasks] new task: Gather sand");
        assert_eq!(lines[3], "[Tasks] more new tasks: 2");
        assert!(news(Russian, &[]).is_empty());
    }
}
