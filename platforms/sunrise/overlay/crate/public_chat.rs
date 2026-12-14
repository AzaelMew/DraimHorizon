//! Chat on the public Sunrise path: the server's lines enter the same feed the native adapter keeps,
//! through `client_chat_received`, so "global chat off", tabs, `/r` and the local history behave as
//! they do on Horizon. The cards that draw this feed are a separate step. Nothing here touches the
//! network: translation joins once the provider path is public.
use crate::{
    chat_archive as archive, chat_feed as model, chat_preferences as options, chat_priority,
    language::Language,
};
use mod_api::{ClientHost, CommandArgumentValue, CommandInvocation, Text, text::TextContent};
use serde_json::{Map, Value, json};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

/// The mod's `sunrise-mod.toml` id.
const ID: &str = "draimhorizon";
/// How often the history is saved while a session runs.
const SAVE_EVERY: Duration = Duration::from_secs(2);
/// Translation keys of a whispered player message, which the feed reads by component.
const WHISPER_KEYS: [&str; 2] = [
    "commands.message.display.incoming",
    "commands.message.display.outgoing",
];

#[derive(Clone)]
pub struct Settings {
    pub language: Language,
    pub preferences: options::Preferences,
    pub priority: chat_priority::Preferences,
    /// The card chat replaces the vanilla chat; off leaves vanilla's.
    pub modern: bool,
    pub translate: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            preferences: options::Preferences::default(),
            priority: chat_priority::Preferences::default(),
            modern: true,
            translate: true,
        }
    }
}

impl Settings {
    /// The saved values, one file a key as the native adapter writes them. A missing or broken
    /// file keeps that value's default, as there.
    fn read(read: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            language: Language::from_code(read("language").as_deref().unwrap_or_default()),
            preferences: read("chat_preferences")
                .and_then(|raw| options::Preferences::decode(&raw).ok())
                .unwrap_or_default(),
            priority: read("chat_priority")
                .and_then(|raw| chat_priority::Preferences::decode(&raw).ok())
                .unwrap_or_default(),
            modern: read("chat_modern").as_deref() != Some("false"),
            translate: read("chat_translate").as_deref() != Some("false"),
        }
    }
}

pub struct State {
    pub feed: model::Feed,
    pub tabs: model::Tabs,
    pub settings: Settings,
    pub started: Instant,
    loaded: bool,
    /// Lower-case names of pinned friends, refreshed on capture.
    pub friends: Vec<String>,
    archive: Option<archive::Worker>,
    archive_scope: Option<String>,
    archive_generation: u64,
    archive_loading: bool,
    archive_snapshot: Option<Value>,
    archive_saved: Instant,
}

impl Default for State {
    fn default() -> Self {
        Self {
            feed: model::Feed::default(),
            tabs: model::Tabs::default(),
            settings: Settings::default(),
            started: Instant::now(),
            loaded: false,
            friends: Vec::new(),
            archive: None,
            archive_scope: None,
            archive_generation: 0,
            archive_loading: false,
            archive_snapshot: None,
            archive_saved: Instant::now(),
        }
    }
}

impl State {
    fn important(&self, name: &str) -> bool {
        let friend = self.friends.iter().any(|f| f.eq_ignore_ascii_case(name));
        self.settings.priority.rule(name, friend).is_some()
    }

    fn shows(&self, entry: &model::Entry) -> bool {
        let important = entry.kind.is_chat() && self.important(&entry.name);
        !model::hidden_by_global_off(self.settings.preferences, entry.kind, important)
            && self.tabs.selected.shows_with_friends(entry, important)
    }

    /// Lines the card list shows: chat, system lines, and inline events.
    pub fn main_entry(&self, entry: &model::Entry) -> bool {
        let p = self.settings.preferences;
        entry.kind.is_chat()
            || entry.kind == model::Kind::System
            || (p.notifications == options::NotificationStyle::Inline
                && match entry.kind {
                    model::Kind::Presence => p.presence,
                    model::Kind::Death => p.deaths,
                    _ => false,
                })
    }

    /// Record one line, keeping the reader's place while they scroll history.
    fn capture(&mut self, line: &str, component: Option<(&Value, bool)>, show_players: bool) {
        let now = self.started.elapsed().as_millis() as u64;
        let preferences = self.settings.preferences;
        let anchor = (self.feed.scroll > 0)
            .then(|| {
                self.feed
                    .entries
                    .iter()
                    .rev()
                    .filter(|e| self.main_entry(e) && self.shows(e))
                    .nth(self.feed.scroll)
                    .map(|e| e.id)
            })
            .flatten();
        let added = match component {
            Some((component, true)) => self.feed.push_component(line, component, now, preferences),
            Some((component, false)) => {
                self.feed
                    .push_player_component(line, component, now, preferences)
            }
            None => self.feed.push_with(line, now, preferences),
        };
        if added.is_some()
            && let Some(entry) = self.feed.entries.back()
        {
            let important = entry.kind.is_chat() && self.important(&entry.name);
            if !model::hidden_by_global_off(preferences, entry.kind, important)
                && entry.kind != model::Kind::Whisper(model::Whisper::Outgoing)
                && (entry.channel != model::Channel::Whisper || show_players)
            {
                let channel = entry.channel;
                self.tabs.record(channel);
                if important && channel != model::Channel::Party {
                    self.tabs.record(model::Channel::Party);
                }
            }
        }
        if let Some(anchor) = anchor
            && let Some(position) = self
                .feed
                .entries
                .iter()
                .rev()
                .filter(|e| self.main_entry(e) && self.shows(e))
                .position(|e| e.id == anchor)
            && position > 0
        {
            self.feed.scroll = position;
        }
    }

    fn poll_archive(&mut self) {
        while let Some(result) = self.archive.as_ref().and_then(archive::Worker::poll) {
            if self.archive_scope.as_deref() != Some(&result.scope)
                || self.archive_generation != result.generation
            {
                continue;
            }
            self.archive_loading = false;
            if let Err(error) = result
                .entries
                .and_then(|v| self.feed.restore(&v, self.settings.preferences))
            {
                eprintln!("[DraimHorizon] {error}");
            }
        }
    }

    fn save_archive(&mut self, wait: bool) {
        if self.archive_loading {
            return;
        }
        let (Some(scope), Some(worker)) = (self.archive_scope.clone(), &self.archive) else {
            return;
        };
        self.archive_saved = Instant::now();
        if worker.failed() {
            self.archive_snapshot = None;
        }
        let snapshot = self.feed.archive();
        if self.archive_snapshot.as_ref() != Some(&snapshot)
            && worker.save(scope, snapshot.clone(), wait)
        {
            self.archive_snapshot = Some(snapshot);
        }
    }

    /// Save what the session holds before its feed is dropped.
    fn finish_archive(&mut self) {
        self.poll_archive();
        if self.archive_loading {
            if let (Some(worker), Some(scope)) = (&self.archive, &self.archive_scope)
                && !worker.merge(scope.clone(), self.feed.archive())
            {
                eprintln!("[DraimHorizon] Cannot queue pending chat history merge");
            }
            return;
        }
        self.save_archive(true);
    }

    fn reset(&mut self) {
        self.finish_archive();
        self.archive_scope = None;
        self.archive_snapshot = None;
        self.archive_loading = false;
        self.feed.clear();
        self.tabs = model::Tabs::default();
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The public chat state. Never hold it across a host call that can re-enter the mod (sending
/// chat or commands): decide under the lock, release it, then act.
pub fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

/// The mod's data folder, migrated from the legacy name as the shulker preview reads it.
fn data_dir(host: &dyn ClientHost) -> PathBuf {
    crate::data_storage::settings_data_dir(|| {
        host.instance_dir()
            .join("sunrise-mods/.sunrise-mod-data")
            .join(ID)
    })
}

fn load_settings(host: &dyn ClientHost) {
    if state(|s| s.loaded) {
        return;
    }
    let dir = data_dir(host);
    let settings = Settings::read(|key| {
        std::fs::read_to_string(dir.join(key))
            .ok()
            .map(|v| v.trim().to_owned())
    });
    state(|s| {
        s.feed.reconfigure(settings.preferences);
        s.settings = settings;
        s.loaded = true;
    });
}

/// Forget the loaded settings so the next line reads the files again (after the menu saved them).
pub fn reload_settings() {
    state(|s| s.loaded = false);
}

/// The local history's key for this connection: the server and the account, as on Horizon.
/// `None` in singleplayer and before the player exists.
fn archive_scope(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    let address = server.address?;
    if server.integrated_local || address.is_empty() {
        return None;
    }
    let uuid = host.local_player()?.uuid();
    Some(format!(
        "server:{}#{uuid:032x}",
        address.to_ascii_lowercase()
    ))
}

fn friends() -> Vec<String> {
    crate::client_state::state(|c| {
        c.party
            .as_ref()
            .map(|p| {
                p.friends()
                    .into_iter()
                    .map(|f| f.name.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Once a client tick: follow the connection's history scope and save the feed every few seconds.
pub fn tick(host: &dyn ClientHost) {
    if !host.on(ID) {
        state(|s| {
            if s.archive_scope.is_some() {
                s.reset();
            }
        });
        return;
    }
    let current = archive_scope(host);
    if state(|s| s.archive_scope == current) {
        state(|s| {
            s.poll_archive();
            if s.archive_saved.elapsed() >= SAVE_EVERY {
                s.save_archive(false);
            }
        });
        return;
    }
    load_settings(host);
    let root = host.config_dir().join("claim_borders").join("chat-history");
    state(|s| {
        s.reset();
        if s.archive.is_none() {
            match archive::Worker::new(root) {
                Ok(worker) => s.archive = Some(worker),
                Err(_) => eprintln!("[DraimHorizon] Cannot initialize local chat history"),
            }
        }
        s.archive_generation = s.archive_generation.wrapping_add(1);
        s.archive_scope = current;
        if let (Some(worker), Some(scope)) = (&s.archive, &s.archive_scope) {
            s.archive_loading = worker.load(scope.clone(), s.archive_generation);
        }
    });
}

/// The level went away (disconnect, world change): save and drop the session's feed.
pub fn level_unload() {
    state(State::reset);
}

/// A line from the server, before it shows. Returns true to drop it: public chat that
/// "global chat off" hides. Everything else is recorded and left to the game.
pub fn received(host: &dyn ClientHost, system: bool, overlay: bool, message: &Text) -> bool {
    if overlay || !host.on(ID) {
        return false;
    }
    load_settings(host);
    let line = host.text_string(message);
    let component = text_json(message);
    let whisper = !system
        && component["translate"]
            .as_str()
            .is_some_and(|key| WHISPER_KEYS.contains(&key));
    let friends = friends();
    state(|s| {
        s.friends = friends;
        let preferences = s.settings.preferences;
        if preferences.hide_global
            && model::line_hidden_by_global_off(preferences, &line, |name| s.important(name))
        {
            return true;
        }
        let component = if system {
            Some((&component, true))
        } else if whisper {
            Some((&component, false))
        } else {
            None
        };
        // The game's Chat option decides what the client shows; it hid nothing that reached here.
        s.capture(&line, component, true);
        false
    })
}

/// `/r` and `/reply`: whisper the last player who whispered in this connection.
pub fn reply_command(host: &mut dyn ClientHost, invocation: &CommandInvocation) -> Option<i32> {
    load_settings(&*host);
    let body = invocation
        .arguments
        .iter()
        .find_map(|argument| match &argument.value {
            CommandArgumentValue::String(value) if argument.name == "message" => {
                Some(value.trim().to_owned())
            }
            _ => None,
        })
        .unwrap_or_default();
    let (language, sender) = state(|s| (s.settings.language, s.feed.last_whisper_sender.clone()));
    let notice = |host: &mut dyn ClientHost, ru: &str, en: &str| {
        let _ = host.chat_line(Text::literal(language.text(ru, en)));
        None
    };
    if body.is_empty() {
        return notice(
            host,
            "Использование /r <текст> или /reply <текст>",
            "Usage: /r <text> or /reply <text>",
        );
    }
    let Some(name) = sender.filter(|_| archive_scope(&*host).is_some()) else {
        return notice(
            host,
            "В этом подключении ещё не было входящих ЛС.",
            "No incoming whispers in this connection yet.",
        );
    };
    let message = format!("/msg {name} {body}");
    if message.encode_utf16().count() > 256 {
        return notice(
            host,
            "Слишком длинное личное сообщение.",
            "The private message is too long.",
        );
    }
    // No lock is held here: the command path runs every mod's command hooks.
    host.send_chat(&message).ok().map(|()| 1)
}

/// A component as the vanilla JSON the feed reads: `text`, `translate` with its `with`
/// arguments, and `extra` children. Other content keeps only its literal fallback.
pub fn text_json(text: &Text) -> Value {
    let mut value = Map::new();
    match &text.content {
        TextContent::Literal(literal) => {
            value.insert("text".into(), json!(literal));
        }
        TextContent::Translatable {
            key,
            fallback,
            arguments,
        } => {
            value.insert("translate".into(), json!(key));
            if !arguments.is_empty() {
                value.insert(
                    "with".into(),
                    Value::Array(arguments.iter().map(text_json).collect()),
                );
            }
            if let Some(fallback) = fallback {
                value.insert("fallback".into(), json!(fallback));
            }
        }
        _ => {
            value.insert("text".into(), json!(""));
        }
    }
    if !text.children.is_empty() {
        value.insert(
            "extra".into(),
            Value::Array(text.children.iter().map(text_json).collect()),
        );
    }
    Value::Object(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whisper(key: &str, name: &str, body: &str) -> Text {
        Text::translate(key, vec![Text::literal(name), Text::literal(body)])
    }

    #[test]
    fn components_keep_the_fields_the_feed_reads() {
        let value = text_json(&Text::literal("[Party] ").append(whisper(
            "commands.message.display.incoming",
            "Alex",
            "hi",
        )));
        assert_eq!(value["text"], "[Party] ");
        assert_eq!(
            value["extra"][0]["translate"],
            "commands.message.display.incoming"
        );
        assert_eq!(value["extra"][0]["with"][0]["text"], "Alex");
        assert_eq!(value["extra"][0]["with"][1]["text"], "hi");
    }

    #[test]
    fn a_whisper_component_names_the_reply_target() {
        let mut state = State::default();
        let component = text_json(&whisper("commands.message.display.incoming", "Alex", "hi"));
        state.capture("Alex whispers to you: hi", Some((&component, false)), true);
        assert_eq!(state.feed.last_whisper_sender.as_deref(), Some("Alex"));
        // A plain player line that only looks like a whisper does not.
        let mut spoofed = State::default();
        spoofed.capture("<Mallory> Bob whispers to you: hi", None, true);
        assert_eq!(spoofed.feed.last_whisper_sender, None);
    }

    #[test]
    fn saved_settings_keep_defaults_for_missing_or_broken_files() {
        let settings = Settings::read(|key| match key {
            "language" => Some("en".into()),
            "chat_modern" => Some("false".into()),
            "chat_preferences" => Some("not json".into()),
            _ => None,
        });
        assert_eq!(settings.language, Language::English);
        assert!(!settings.modern);
        assert!(settings.translate);
        assert_eq!(
            settings.preferences.encode(),
            options::Preferences::default().encode()
        );
    }

    #[test]
    fn capture_counts_unread_tabs_and_keeps_the_history_place() {
        let mut state = State::default();
        for i in 0..5 {
            state.capture(&format!("<Alex> line {i}"), None, true);
        }
        state.feed.scroll = 2;
        let anchored = state
            .feed
            .entries
            .iter()
            .rev()
            .nth(2)
            .map(|e| e.id)
            .unwrap();
        state.capture("<Alex> newest", None, true);
        let now_at = state
            .feed
            .entries
            .iter()
            .rev()
            .nth(state.feed.scroll)
            .map(|e| e.id);
        assert_eq!(now_at, Some(anchored), "the reader keeps the same line");
        // "All" has no unread count; a whisper counts on its own tab.
        assert_eq!(state.tabs.unread(model::Channel::Whisper), 0);
        let component = text_json(&whisper(
            "commands.message.display.incoming",
            "Alex",
            "psst",
        ));
        state.capture(
            "Alex whispers to you: psst",
            Some((&component, false)),
            true,
        );
        assert_eq!(state.tabs.unread(model::Channel::Whisper), 1);
    }
}
