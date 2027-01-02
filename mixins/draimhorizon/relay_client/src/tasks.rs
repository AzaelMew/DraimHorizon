use crate::translation::Language;
use serde_json::{Map, Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, VecDeque},
    time::Instant,
};

pub const NOTE_LIMIT: usize = 500;
pub const AMOUNT_LIMIT: u64 = 999_999_999;
pub const SECONDS_LIMIT: u64 = 86_400;
const TITLE_LIMIT: usize = 65;
const DESCRIPTION_LIMIT: usize = 500;
const LIVE_LIMIT: usize = 500;
const CLOSED_LIMIT: usize = 50;
const REVIEWED_LIMIT: usize = 100;
const REMOVED_LIMIT: usize = 500;
const SEEN_LIMIT: usize = 500;

macro_rules! wire_enum {
    ($name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            #[default]
            Unknown,
        }
        impl $name {
            fn parse(value: &Value) -> Self {
                match value.as_str() {
                    $(Some($text) => Self::$variant,)+
                    _ => Self::Unknown,
                }
            }
        }
    };
}
wire_enum!(TaskState { Open = "open", Active = "active", Completed = "completed", Cancelled = "cancelled" });
wire_enum!(MyState { Available = "available", Accepted = "accepted", Done = "done", Closed = "closed" });
wire_enum!(Mode { Individual = "individual", Shared = "shared", PerPerson = "per_person" });
wire_enum!(Priority { Low = "low", Medium = "medium", High = "high", Urgent = "urgent" });
wire_enum!(Unit { Item = "item", Custom = "unit", Second = "second" });
wire_enum!(RewardKind { MarketHalf = "market_half", FixedPool = "fixed_pool", Hourly = "hourly", Unpaid = "unpaid" });
wire_enum!(ClaimState { Pending = "pending", Approved = "approved", Partial = "partially_approved", Rejected = "rejected" });
wire_enum!(Payout { Accruing = "accruing", Due = "due", Paid = "paid" });

fn clean(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !(c.is_control() || *c == '\u{a7}'))
        .take(limit)
        .collect()
}
fn id(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .map(str::to_owned)
}
fn optional(value: &Value) -> Option<Option<u64>> {
    if value.is_null() {
        Some(None)
    } else {
        value.as_u64().map(Some)
    }
}
fn optional_time(value: &Value) -> Option<Option<i64>> {
    if value.is_null() {
        Some(None)
    } else {
        time(value.as_str()?).map(Some)
    }
}
pub fn time(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if !text.is_ascii()
        || bytes.len() < 20
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let fraction = text[19..].strip_suffix('Z')?;
    if !fraction.is_empty()
        && !fraction
            .strip_prefix('.')
            .is_some_and(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let number = |from: usize, to: usize| {
        let part = &text[from..to];
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<i64>().ok())
            .flatten()
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Localized(BTreeMap<String, String>);
impl Localized {
    pub fn new(entries: &[(&str, &str)]) -> Self {
        Self(
            entries
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        )
    }
    fn parse(value: &Value, limit: usize) -> Option<Self> {
        let entries = value.as_object()?;
        Some(Self(
            entries
                .iter()
                .filter_map(|(language, text)| {
                    let text = clean(text.as_str()?, limit);
                    (!text.trim().is_empty()).then(|| (language.clone(), text))
                })
                .collect(),
        ))
    }
    pub fn get(&self, language: Language) -> &str {
        let wanted = match language {
            Language::Russian => "ru",
            Language::English => "en",
        };
        self.0
            .get(wanted)
            .or_else(|| self.0.get("en"))
            .or_else(|| self.0.values().next())
            .map_or("", String::as_str)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub unit: Unit,
    pub target: u64,
    pub approved: u64,
    pub mine: u64,
    pub my_pending: u64,
    pub remaining: u64,
    pub pending_total: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reward {
    pub kind: RewardKind,
    pub market_coins_per_item: Option<u64>,
    pub pool_coins: Option<u64>,
    pub hourly_coins: Option<u64>,
    pub market_share_bps: Option<u64>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub revision: u64,
    pub title: Localized,
    pub description: Localized,
    pub state: TaskState,
    pub my_state: MyState,
    pub can_accept: bool,
    pub mandatory: bool,
    pub mode: Mode,
    pub priority: Priority,
    pub due_at: Option<i64>,
    pub progress: Progress,
    pub display: Option<(String, u64)>,
    pub reward: Reward,
    pub requires_worked_seconds: bool,
}
impl Task {
    fn parse(v: &Value) -> Option<Self> {
        let p = &v["progress"];
        let r = &v["reward"];
        let display = if v["display"].is_null() {
            None
        } else {
            let items = v["display"]["items_per_unit"].as_u64().filter(|n| *n > 0)?;
            Some((clean(v["display"]["unit"].as_str()?, 32), items))
        };
        Some(Self {
            id: id(&v["id"])?,
            revision: v["revision"].as_u64()?,
            title: Localized::parse(&v["title"], TITLE_LIMIT)?,
            description: if v["description"].is_null() {
                Localized::default()
            } else {
                Localized::parse(&v["description"], DESCRIPTION_LIMIT)?
            },
            state: TaskState::parse(&v["state"]),
            my_state: MyState::parse(&v["my_state"]),
            can_accept: v["can_accept"].as_bool()?,
            mandatory: v["mandatory"].as_bool()?,
            mode: Mode::parse(&v["mode"]),
            priority: Priority::parse(&v["priority"]),
            due_at: optional_time(&v["due_at"])?,
            progress: Progress {
                unit: Unit::parse(&p["unit"]),
                target: p["target"].as_u64()?,
                approved: p["approved"].as_u64()?,
                mine: p["mine"].as_u64()?,
                my_pending: p["my_pending"].as_u64()?,
                remaining: p["remaining"].as_u64()?,
                pending_total: p["pending_total"].as_u64()?,
            },
            display,
            reward: Reward {
                kind: RewardKind::parse(&r["kind"]),
                market_coins_per_item: optional(&r["market_coins_per_item"])?,
                pool_coins: optional(&r["pool_coins"])?,
                hourly_coins: optional(&r["hourly_coins"])?,
                market_share_bps: optional(&r["market_share_bps"])?,
            },
            requires_worked_seconds: v["requires_worked_seconds"].as_bool()?,
        })
    }
    pub fn live(&self) -> bool {
        matches!(self.state, TaskState::Open | TaskState::Active)
    }
    pub fn working(&self) -> bool {
        self.live() && self.my_state == MyState::Accepted
    }
    pub fn acceptable(&self) -> bool {
        self.live() && self.can_accept
    }
    pub fn submittable(&self) -> bool {
        self.working() && self.progress.unit != Unit::Unknown && self.progress.remaining > 0
    }
    pub fn releasable(&self) -> bool {
        self.working()
            && !self.mandatory
            && self.progress.mine == 0
            && self.progress.my_pending == 0
    }
    fn rank(&self) -> u8 {
        match (self.live(), self.my_state == MyState::Accepted) {
            (true, true) => 0,
            (true, false) if self.can_accept => 1,
            (true, false) => 2,
            _ => 3,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claim {
    pub id: String,
    pub task_id: String,
    pub state: ClaimState,
    pub amount: u64,
    pub worked_seconds: Option<u64>,
    pub approved_amount: Option<u64>,
    pub approved_worked_seconds: Option<u64>,
    pub note: String,
    pub reason: String,
    pub created_at: i64,
    pub reviewed_at: Option<i64>,
}
impl Claim {
    fn parse(v: &Value) -> Option<Self> {
        let text = |value: &Value| clean(value.as_str().unwrap_or_default(), NOTE_LIMIT);
        Some(Self {
            id: id(&v["id"])?,
            task_id: id(&v["task_id"])?,
            state: ClaimState::parse(&v["state"]),
            amount: v["amount"].as_u64()?,
            worked_seconds: optional(&v["worked_seconds"])?,
            approved_amount: optional(&v["approved_amount"])?,
            approved_worked_seconds: optional(&v["approved_worked_seconds"])?,
            note: text(&v["note"]),
            reason: text(&v["reason"]),
            created_at: time(v["created_at"].as_str()?)?,
            reviewed_at: optional_time(&v["reviewed_at"])?,
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Week {
    pub ends_at: i64,
    pub base: u64,
    pub bonus: u64,
    pub total: u64,
    pub unpriced: u64,
    pub payout: Payout,
    pub due: u64,
    pub paid: u64,
}
impl Week {
    fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            ends_at: time(v["week_ends_at"].as_str()?)?,
            base: v["base_coins"].as_u64()?,
            bonus: v["approved_bonus_coins"].as_u64()?,
            total: v["total_coins"].as_u64()?,
            unpriced: v["unpriced_claims"].as_u64()?,
            payout: Payout::parse(&v["payout"]),
            due: v["due_coins"].as_u64()?,
            paid: v["paid_coins"].as_u64()?,
        })
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Salary {
    pub current: Week,
    pub previous: Option<Week>,
}
impl Salary {
    fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            current: Week::parse(v)?,
            previous: if v["previous_week"].is_null() {
                None
            } else {
                Some(Week::parse(&v["previous_week"])?)
            },
        })
    }
}

#[derive(Clone, Debug)]
struct Kept<T> {
    item: T,
    raw: Value,
    touched: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Store {
    cursor: String,
    tasks: BTreeMap<String, Kept<Task>>,
    claims: BTreeMap<String, Kept<Claim>>,
    salary: Option<(Salary, Value)>,
    removed: BTreeMap<String, u64>,
    seen: VecDeque<String>,
    clock: u64,
}
#[derive(Debug, Default)]
pub struct Page {
    pub news: Vec<Task>,
    pub more: bool,
}
impl Store {
    pub fn cursor(&self) -> &str {
        &self.cursor
    }
    pub fn expire(&mut self) {
        self.cursor.clear();
    }
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.get(id).map(|kept| &kept.item)
    }
    pub fn snapshot(&mut self, value: &Value) -> Option<()> {
        let mut next = Self {
            cursor: id(&value["cursor"])?,
            seen: self.seen.clone(),
            ..Self::default()
        };
        for task in value["tasks"].as_array()?.iter().rev() {
            next.put_task(task)?;
        }
        for claim in value["claims"].as_array()?.iter().rev() {
            next.put_claim(claim)?;
        }
        next.put_salary(&value["salary"])?;
        next.trim();
        *self = next;
        Some(())
    }
    pub fn changes(&mut self, value: &Value) -> Option<Page> {
        let cursor = id(&value["cursor"])?;
        let more = value["has_more"].as_bool()?;
        let events = value["events"].as_array()?;
        let mut next = self.clone();
        let mut created = Vec::new();
        for event in events {
            let event_id = id(&event["id"])?;
            let fresh = !next.seen.contains(&event_id);
            match event["type"].as_str()? {
                kind @ ("task.created" | "task.updated") => {
                    let known = next.tasks.contains_key(event["task"]["id"].as_str()?);
                    let stored = next.put_task(&event["task"])?;
                    if kind == "task.created" && stored && fresh && !known {
                        created.push(id(&event["task"]["id"])?);
                    }
                }
                "task.removed" => {
                    next.remove_task(&id(&event["task_id"])?, event["revision"].as_u64()?);
                }
                "claim.updated" => next.put_claim(&event["claim"])?,
                "claim.removed" => {
                    next.claims.remove(event["claim_id"].as_str()?);
                }
                "salary.updated" => next.put_salary(&event["salary"])?,
                _ => {}
            }
            if fresh {
                next.seen.push_back(event_id);
                if next.seen.len() > SEEN_LIMIT {
                    next.seen.pop_front();
                }
            }
        }
        next.trim();
        next.cursor = cursor;
        let news = created
            .iter()
            .filter_map(|id| next.task(id))
            .filter(|task| task.live())
            .cloned()
            .collect();
        *self = next;
        Some(Page { news, more })
    }
    pub fn put_task(&mut self, raw: &Value) -> Option<bool> {
        let item = Task::parse(raw)?;
        let newest = self
            .tasks
            .get(&item.id)
            .map(|kept| kept.item.revision)
            .max(self.removed.get(&item.id).copied());
        if newest.is_some_and(|revision| item.revision <= revision) {
            return Some(false);
        }
        self.removed.remove(&item.id);
        self.clock += 1;
        self.tasks.insert(
            item.id.clone(),
            Kept {
                item,
                raw: raw.clone(),
                touched: self.clock,
            },
        );
        Some(true)
    }
    pub fn put_claim(&mut self, raw: &Value) -> Option<()> {
        let item = Claim::parse(raw)?;
        if item.state == ClaimState::Pending
            && self
                .claims
                .get(&item.id)
                .is_some_and(|kept| kept.item.state != ClaimState::Pending)
        {
            return Some(());
        }
        self.clock += 1;
        self.claims.insert(
            item.id.clone(),
            Kept {
                item,
                raw: raw.clone(),
                touched: self.clock,
            },
        );
        Some(())
    }
    fn put_salary(&mut self, raw: &Value) -> Option<()> {
        self.salary = Some((Salary::parse(raw)?, raw.clone()));
        Some(())
    }
    pub fn remove_task(&mut self, id: &str, revision: u64) {
        if self
            .task(id)
            .is_some_and(|current| current.revision > revision)
        {
            return;
        }
        self.tasks.remove(id);
        let kept = self.removed.entry(id.to_owned()).or_default();
        *kept = revision.max(*kept);
        while self.removed.len() > REMOVED_LIMIT {
            self.removed.pop_first();
        }
    }
    fn trim(&mut self) {
        let mut reviewed: Vec<_> = self
            .claims
            .values()
            .filter(|kept| kept.item.state != ClaimState::Pending)
            .map(|kept| (Reverse(kept.item.reviewed_at), kept.item.id.clone()))
            .collect();
        reviewed.sort();
        for (_, id) in reviewed.into_iter().skip(REVIEWED_LIMIT) {
            self.claims.remove(&id);
        }
        let pending: BTreeSet<_> = self
            .claims
            .values()
            .filter(|kept| kept.item.state == ClaimState::Pending)
            .map(|kept| kept.item.task_id.clone())
            .collect();
        for (live, limit) in [(true, LIVE_LIMIT), (false, CLOSED_LIMIT)] {
            let mut tasks: Vec<_> = self
                .tasks
                .values()
                .filter(|kept| kept.item.live() == live)
                .map(|kept| (Reverse(kept.touched), kept.item.id.clone()))
                .collect();
            tasks.sort();
            for (_, id) in tasks.into_iter().skip(limit) {
                if !pending.contains(&id) {
                    self.tasks.remove(&id);
                }
            }
        }
    }
    pub fn tasks(&self) -> Vec<Task> {
        let mut tasks: Vec<_> = self.tasks.values().collect();
        tasks.sort_by_key(|kept| {
            let task = &kept.item;
            let rank = task.rank();
            let order = if rank == 3 {
                (0, i64::MAX)
            } else {
                (
                    match task.priority {
                        Priority::Urgent => 0,
                        Priority::High => 1,
                        Priority::Medium | Priority::Unknown => 2,
                        Priority::Low => 3,
                    },
                    task.due_at.unwrap_or(i64::MAX),
                )
            };
            (rank, order, Reverse(kept.touched))
        });
        tasks.into_iter().map(|kept| kept.item.clone()).collect()
    }
    pub fn claims(&self) -> Vec<Claim> {
        let mut claims: Vec<_> = self.claims.values().map(|k| k.item.clone()).collect();
        claims.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
        claims
    }
    pub fn salary(&self) -> Option<Salary> {
        self.salary.as_ref().map(|(salary, _)| *salary)
    }
    pub fn to_json(&self) -> Value {
        fn newest_first<T>(items: &BTreeMap<String, Kept<T>>) -> Vec<&Value> {
            let mut kept: Vec<_> = items.values().collect();
            kept.sort_by_key(|k| Reverse(k.touched));
            kept.into_iter().map(|k| &k.raw).collect()
        }
        json!({
            "cursor": self.cursor,
            "tasks": newest_first(&self.tasks),
            "claims": newest_first(&self.claims),
            "salary": self.salary.as_ref().map(|(_, raw)| raw),
            "removed": self.removed,
            "seen": self.seen,
        })
    }
    pub fn from_json(value: &Value) -> Option<Self> {
        let mut store = Self::default();
        store.snapshot(value)?;
        let empty = Map::new();
        store.removed = value["removed"]
            .as_object()
            .unwrap_or(&empty)
            .iter()
            .filter_map(|(id, revision)| Some((id.clone(), revision.as_u64()?)))
            .collect();
        store.seen = value["seen"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(id)
            .collect();
        Some(store)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Linked(String),
    Unlinked,
    UnlinkedOffline,
    LinkLost,
    Accepted,
    Released,
    Submitted,
    Offline,
    BadResponse,
    NotSaved,
    Busy,
    Refused(String, Option<u64>),
}
impl Message {
    pub fn text(&self, language: Language) -> String {
        let text = match self {
            Self::Linked(player) => {
                return format!(
                    "{}: {player}",
                    language.text("Аккаунт привязан", "Account linked")
                );
            }
            Self::Refused(code, Some(remaining)) if code == "amount_exceeds_remaining" => {
                return format!(
                    "{}: {remaining}",
                    language.text("Слишком много. Осталось", "Too much. Remaining")
                );
            }
            Self::Unlinked => language.text("Аккаунт отвязан", "Account unlinked"),
            Self::UnlinkedOffline => language.text(
                "Отвязано только здесь: сервер не ответил. Выполните /unpair в Discord",
                "Unlinked here only: no answer from the server. Run /unpair in Discord",
            ),
            Self::LinkLost => language.text(
                "Сервер не ответил. Возьмите новый код: /pair в Discord",
                "No answer from the server. Get a new code: /pair in Discord",
            ),
            Self::Accepted => language.text("Задание принято", "Task accepted"),
            Self::Released => language.text("Вы отказались от задания", "Task released"),
            Self::Submitted => language.text("Отправлено на проверку", "Sent for review"),
            Self::Offline => language.text(
                "Нет связи с сервером заданий; повторю сам",
                "Cannot reach the task server; retrying",
            ),
            Self::BadResponse => language.text(
                "Сервер заданий ответил непонятно; повторю сам",
                "Unexpected answer from the task server; retrying",
            ),
            Self::NotSaved => language.text(
                "Не удалось записать файл заданий; ничего не отправлено",
                "Cannot save the task file; nothing was sent",
            ),
            Self::Busy => language.text(
                "Прошлое действие ещё отправляется",
                "The previous action is still being sent",
            ),
            Self::Refused(code, _) => match code.as_str() {
                "invalid_code" => language.text(
                    "Код неверен или устарел. Возьмите новый: /pair в Discord",
                    "The code is wrong or expired. Get a new one: /pair in Discord",
                ),
                "invalid_token" | "token_revoked" => language.text(
                    "Привязка закончилась. Возьмите новый код: /pair в Discord",
                    "The link has ended. Get a new code: /pair in Discord",
                ),
                "link_required" => language.text(
                    "Сначала привяжите Minecraft в Discord: /link",
                    "First link Minecraft in Discord: /link",
                ),
                "worker_required" => language.text(
                    "Задания доступны только рабочим клана",
                    "Tasks are only for clan workers",
                ),
                "task_not_found" => language.text(
                    "Задание больше недоступно",
                    "The task is no longer available",
                ),
                "release_blocked" => language.text(
                    "Нельзя отказаться: есть сданная работа или задание обязательное",
                    "Cannot release: work was submitted or the task is mandatory",
                ),
                "task_closed" => language.text("Задание закрыто", "The task is closed"),
                "task_full" => language.text("Мест больше нет", "The task is full"),
                "already_accepted" => {
                    language.text("Задание уже принято", "The task is already accepted")
                }
                "not_accepted" => language.text("Сначала примите задание", "Accept the task first"),
                "amount_exceeds_remaining" | "invalid_amount" => {
                    language.text("Неверное количество", "Invalid amount")
                }
                "invalid_duration" | "unexpected_duration" => {
                    language.text("Неверное время работы", "Invalid work time")
                }
                "note_too_long" | "payload_too_large" => {
                    language.text("Заметка слишком длинная", "The note is too long")
                }
                "rate_limited" => language.text(
                    "Слишком часто; подождите немного",
                    "Too many requests; wait a moment",
                ),
                _ => language.text("Сервер отклонил действие", "The server refused the action"),
            },
        };
        text.to_owned()
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub linked: bool,
    pub linking: bool,
    pub player: String,
    pub loaded: bool,
    pub stale: bool,
    pub sending: BTreeSet<String>,
    pub tasks: Vec<Task>,
    pub claims: Vec<Claim>,
    pub salary: Option<Salary>,
    pub pinned: Option<String>,
    pub message: Option<Message>,
    pub submitted: u64,
    pub synced: Option<Instant>,
}
impl View {
    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }
    pub fn pinned_task(&self) -> Option<&Task> {
        self.task(self.pinned.as_deref()?)
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    pub fn task(id: &str, revision: u64) -> Value {
        json!({
            "id": id, "revision": revision,
            "title": {"en": "Gather sand", "ru": "Добыть песок"},
            "description": {"en": "Deliver to main storage."},
            "state": "active", "my_state": "available", "can_accept": true,
            "mandatory": false, "mode": "shared", "priority": "medium",
            "due_at": "2027-01-03T12:00:00Z",
            "progress": {"unit": "item", "target": 5184, "approved": 1728, "mine": 0,
                "my_pending": 0, "remaining": 3456, "pending_total": 0},
            "display": {"unit": "shulker", "items_per_unit": 1728},
            "reward": {"kind": "market_half", "market_coins_per_item": null, "pool_coins": null,
                "hourly_coins": null, "market_share_bps": 5000},
            "requires_worked_seconds": false
        })
    }
    pub fn accepted(id: &str, revision: u64) -> Value {
        let mut value = task(id, revision);
        value["my_state"] = json!("accepted");
        value["can_accept"] = json!(false);
        value
    }
    pub fn claim(id: &str, state: &str) -> Value {
        let reviewed = state != "pending";
        json!({
            "id": id, "task_id": "42", "state": state, "amount": 1728, "worked_seconds": null,
            "approved_amount": if reviewed { json!(864) } else { Value::Null },
            "approved_worked_seconds": null, "note": "One full box in main storage",
            "reason": if reviewed { json!("864 items confirmed in storage") } else { Value::Null },
            "created_at": "2027-01-01T10:00:00Z",
            "reviewed_at": if reviewed { json!("2027-01-01T10:05:00Z") } else { Value::Null }
        })
    }
    pub fn salary(total: u64) -> Value {
        let week = json!({"week_ends_at": "2026-12-27T17:00:00Z", "base_coins": 500,
            "approved_bonus_coins": 50, "total_coins": 550, "unpriced_claims": 0,
            "payout": "paid", "due_coins": 0, "paid_coins": 550});
        json!({"week_ends_at": "2027-01-03T17:00:00Z", "base_coins": 500,
            "approved_bonus_coins": total - 500, "total_coins": total, "unpriced_claims": 0,
            "payout": "accruing", "due_coins": 0, "paid_coins": 0, "previous_week": week})
    }
    pub fn snapshot(cursor: &str, tasks: Vec<Value>) -> Value {
        json!({"cursor": cursor, "tasks": tasks, "claims": [], "salary": salary(600)})
    }
    pub fn changes(cursor: &str, more: bool, events: Vec<Value>) -> Value {
        json!({"cursor": cursor, "has_more": more, "events": events})
    }
}

#[cfg(test)]
mod tests {
    use super::{fixtures::*, *};
    #[test]
    fn times_are_read_as_utc_and_bad_ones_refused() {
        assert_eq!(time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(time("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(time("2027-01-03T12:00:00Z"), Some(1_798_977_600));
        assert_eq!(time("2027-01-03T12:00:00.250Z"), Some(1_798_977_600));
        for bad in [
            "",
            "2027-01-03",
            "2027-13-03T12:00:00Z",
            "2027-01-03T12:00:00",
            "2027-01-03T12:00:00+01:00",
            "2027-01-03T12:00:00.Z",
            "+027-01-03T12:00:00Z",
        ] {
            assert_eq!(time(bad), None, "{bad}");
        }
    }
    #[test]
    fn text_falls_back_to_english_then_to_any_language() {
        let both = Localized::new(&[("en", "Sand"), ("ru", "Песок")]);
        assert_eq!(both.get(Language::Russian), "Песок");
        assert_eq!(both.get(Language::English), "Sand");
        assert_eq!(
            Localized::new(&[("en", "Sand")]).get(Language::Russian),
            "Sand"
        );
        assert_eq!(
            Localized::new(&[("ru", "Песок")]).get(Language::English),
            "Песок"
        );
        assert_eq!(Localized::default().get(Language::English), "");
    }
    #[test]
    fn formatting_codes_and_long_titles_do_not_reach_the_screen() {
        let mut raw = task("1", 1);
        raw["title"]["en"] = json!(format!("\u{a7}c{}", "a".repeat(200)));
        let title = Task::parse(&raw).unwrap().title;
        assert_eq!(title.get(Language::English).chars().count(), TITLE_LIMIT);
        assert!(!title.get(Language::English).contains('\u{a7}'));
    }
    #[test]
    fn unknown_states_are_read_only_and_missing_fields_refuse_the_task() {
        let mut raw = accepted("1", 1);
        raw["state"] = json!("paused");
        let parsed = Task::parse(&raw).unwrap();
        assert!(!parsed.live() && !parsed.submittable() && !parsed.releasable());
        let mut raw = task("1", 1);
        raw["progress"].as_object_mut().unwrap().remove("remaining");
        assert_eq!(Task::parse(&raw), None);
    }
    #[test]
    fn older_or_equal_revisions_are_ignored_and_removed_tasks_stay_removed() {
        let mut store = Store::default();
        store
            .snapshot(&snapshot("c1", vec![task("42", 7)]))
            .unwrap();
        assert_eq!(store.put_task(&accepted("42", 7)), Some(false));
        assert_eq!(store.put_task(&accepted("42", 8)), Some(true));
        assert_eq!(store.put_task(&task("42", 7)), Some(false));
        assert!(store.task("42").unwrap().working());
        store.remove_task("42", 7);
        assert!(store.task("42").is_some());
        store.remove_task("42", 9);
        assert_eq!(store.put_task(&accepted("42", 9)), Some(false));
        assert!(store.task("42").is_none());
        assert_eq!(store.put_task(&task("42", 10)), Some(true));
    }
    #[test]
    fn a_page_applies_whole_or_not_at_all() {
        let mut store = Store::default();
        store
            .snapshot(&snapshot("c1", vec![task("42", 7)]))
            .unwrap();
        let mut broken = task("43", 1);
        broken["progress"] = Value::Null;
        let page = changes(
            "c3",
            false,
            vec![
                json!({"id": "e1", "type": "task.updated", "task": accepted("42", 8)}),
                json!({"id": "e2", "type": "task.created", "task": broken}),
            ],
        );
        assert!(store.changes(&page).is_none());
        assert_eq!(store.cursor(), "c1");
        assert_eq!(store.task("42").unwrap().revision, 7);
    }
    #[test]
    fn only_newly_visible_live_tasks_are_news_and_only_once() {
        let mut store = Store::default();
        store
            .snapshot(&snapshot("c1", vec![task("42", 7)]))
            .unwrap();
        let mut done = task("44", 2);
        done["state"] = json!("completed");
        let page = changes(
            "c2",
            true,
            vec![
                json!({"id": "e1", "type": "task.created", "task": task("42", 8)}),
                json!({"id": "e2", "type": "task.created", "task": task("43", 1)}),
                json!({"id": "e3", "type": "task.created", "task": task("44", 1)}),
                json!({"id": "e4", "type": "task.updated", "task": done}),
                json!({"id": "e5", "type": "task.created", "task": task("45", 1)}),
                json!({"id": "e6", "type": "task.removed", "task_id": "45", "revision": 2}),
                json!({"id": "e7", "type": "something.new", "data": 1}),
            ],
        );
        let applied = store.changes(&page).unwrap();
        assert!(applied.more);
        let ids: Vec<_> = applied.news.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["43"]);
        store.remove_task("43", 1);
        let again = changes(
            "c3",
            false,
            vec![json!({"id": "e2", "type": "task.created", "task": task("43", 2)})],
        );
        assert!(store.changes(&again).unwrap().news.is_empty());
    }
    #[test]
    fn the_documented_changes_page_is_understood() {
        let mut store = Store::default();
        store
            .snapshot(&snapshot("c100", vec![accepted("42", 9)]))
            .unwrap();
        store.put_claim(&claim("cl9", "pending")).unwrap();
        let mut updated = accepted("42", 12);
        updated["progress"]["mine"] = json!(864);
        let page = changes(
            "c106",
            false,
            vec![
                json!({"id": "e104", "type": "task.updated", "task": updated}),
                json!({"id": "e105", "type": "claim.updated", "claim": claim("cl9", "partially_approved")}),
                json!({"id": "e106", "type": "salary.updated", "salary": salary(700)}),
            ],
        );
        store.changes(&page).unwrap();
        assert_eq!(store.cursor(), "c106");
        assert_eq!(store.task("42").unwrap().progress.mine, 864);
        store.put_claim(&claim("cl9", "pending")).unwrap();
        assert_eq!(store.claims()[0].state, ClaimState::Partial);
        assert_eq!(store.claims()[0].approved_amount, Some(864));
        let salary = store.salary().unwrap();
        assert_eq!(salary.current.total, 700);
        assert_eq!(salary.previous.unwrap().paid, 550);
    }
    #[test]
    fn the_saved_copy_restores_everything_including_what_was_announced() {
        let mut store = Store::default();
        store
            .snapshot(&snapshot("c1", vec![task("42", 7), task("7", 1)]))
            .unwrap();
        store.put_claim(&claim("cl9", "pending")).unwrap();
        store
            .changes(&changes(
                "c2",
                false,
                vec![
                    json!({"id": "e1", "type": "task.created", "task": task("43", 1)}),
                    json!({"id": "e2", "type": "task.removed", "task_id": "7", "revision": 4}),
                ],
            ))
            .unwrap();
        let mut back = Store::from_json(&store.to_json()).unwrap();
        assert_eq!(back.tasks(), store.tasks());
        assert_eq!(back.claims(), store.claims());
        assert_eq!(back.salary(), store.salary());
        assert_eq!(back.cursor(), "c2");
        assert_eq!(back.put_task(&task("7", 4)), Some(false));
        assert!(back.seen.contains(&"e1".to_owned()));
    }
    #[test]
    fn history_is_capped_but_a_task_with_a_pending_claim_stays() {
        let mut tasks: Vec<_> = (0..80)
            .map(|i| {
                let mut raw = task(&format!("t{i}"), 1);
                raw["state"] = json!("completed");
                raw
            })
            .collect();
        let mut waiting = task("42", 1);
        waiting["state"] = json!("completed");
        tasks.push(waiting);
        let mut all = snapshot("c1", tasks);
        all["claims"] = (0..150)
            .map(|i| claim(&format!("r{i}"), "approved"))
            .chain([claim("p", "pending")])
            .collect();
        let mut store = Store::default();
        store.snapshot(&all).unwrap();
        assert_eq!(store.tasks().len(), CLOSED_LIMIT + 1);
        assert!(store.task("t0").is_some() && store.task("42").is_some());
        assert!(store.task("t79").is_none());
        assert_eq!(store.claims().len(), REVIEWED_LIMIT + 1);
    }
    #[test]
    fn my_work_comes_first_and_closed_tasks_last() {
        let mut closed = accepted("a", 1);
        closed["state"] = json!("completed");
        let mut urgent = task("c", 1);
        urgent["priority"] = json!("urgent");
        let mut store = Store::default();
        store
            .snapshot(&snapshot(
                "c1",
                vec![closed, task("b", 1), urgent, accepted("d", 1)],
            ))
            .unwrap();
        let ids: Vec<_> = store.tasks().into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["d", "c", "b", "a"]);
    }
    #[test]
    fn every_message_is_translated() {
        let codes = [
            "invalid_code",
            "invalid_token",
            "token_revoked",
            "link_required",
            "worker_required",
            "task_not_found",
            "release_blocked",
            "task_closed",
            "task_full",
            "already_accepted",
            "not_accepted",
            "request_id_reused",
            "amount_exceeds_remaining",
            "invalid_amount",
            "invalid_duration",
            "unexpected_duration",
            "note_too_long",
            "payload_too_large",
            "rate_limited",
        ];
        let mut messages: Vec<_> = codes
            .iter()
            .flat_map(|c| [None, Some(64)].map(|n| Message::Refused((*c).into(), n)))
            .collect();
        messages.extend([
            Message::Linked("Alex".into()),
            Message::Unlinked,
            Message::UnlinkedOffline,
            Message::LinkLost,
            Message::Accepted,
            Message::Released,
            Message::Submitted,
            Message::Offline,
            Message::BadResponse,
            Message::NotSaved,
            Message::Busy,
        ]);
        let cyrillic = |t: &str| t.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
        for message in messages {
            assert!(cyrillic(&message.text(Language::Russian)), "{message:?}");
            assert!(!cyrillic(&message.text(Language::English)), "{message:?}");
        }
        assert_eq!(
            Message::Refused("amount_exceeds_remaining".into(), Some(64)).text(Language::English),
            "Too much. Remaining: 64"
        );
    }
}
