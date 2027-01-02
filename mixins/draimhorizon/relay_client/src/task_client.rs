use crate::tasks::{Message, Store, Task, View};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{Read, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread::{self, Thread},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);
const POLL_SECONDS: u64 = 45;
const JITTER_SECONDS: u64 = 5;
const BACKOFF_LIMIT: u64 = 300;
const WRITE_RETRY_SECONDS: u64 = 5;
const IDLE: Duration = Duration::from_secs(3600);
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_WRITES: usize = 8;
const MAX_PAGES: usize = 50;
const MAX_NEWS: usize = 100;
static ACTIVE: Mutex<()> = Mutex::new(());

#[derive(Clone, PartialEq)]
pub enum Command {
    Link(String),
    Unlink,
    Refresh,
    Accept(String),
    Release(String),
    Submit {
        task: String,
        amount: u64,
        worked_seconds: Option<u64>,
        note: String,
    },
    Pin(Option<String>),
}
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Link(_) => f.write_str("Link([REDACTED])"),
            Self::Unlink => f.write_str("Unlink"),
            Self::Refresh => f.write_str("Refresh"),
            Self::Accept(task) => f.debug_tuple("Accept").field(task).finish(),
            Self::Release(task) => f.debug_tuple("Release").field(task).finish(),
            Self::Submit { task, amount, .. } => f
                .debug_struct("Submit")
                .field("task", task)
                .field("amount", amount)
                .finish_non_exhaustive(),
            Self::Pin(task) => f.debug_tuple("Pin").field(task).finish(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Accept,
    Release,
    Submit,
}
impl Kind {
    const ALL: [Self; 3] = [Self::Accept, Self::Release, Self::Submit];
    fn name(self) -> &'static str {
        match self {
            Self::Accept => "accept",
            Self::Release => "release",
            Self::Submit => "submit",
        }
    }
}
struct Write {
    kind: Kind,
    task: String,
    body: Value,
}
impl Write {
    fn to_json(&self) -> Value {
        json!({"kind": self.kind.name(), "task": self.task, "body": self.body})
    }
    fn from_json(value: &Value) -> Option<Self> {
        let kind = value["kind"].as_str()?;
        value["body"]["request_id"].as_str()?;
        Some(Self {
            kind: Kind::ALL.into_iter().find(|k| k.name() == kind)?,
            task: value["task"].as_str()?.to_owned(),
            body: value["body"].clone(),
        })
    }
}
enum Reply {
    Json(Value),
    Empty,
    Refused(String, Option<u64>),
    Wait(Duration),
    Down,
}
struct Session {
    token: String,
    player: String,
}
struct Shared {
    view: Mutex<Arc<View>>,
    news: Mutex<Vec<Task>>,
    stop: AtomicBool,
}

pub struct TaskClient {
    shared: Arc<Shared>,
    commands: SyncSender<Command>,
    worker: Option<Thread>,
}
impl TaskClient {
    pub fn start(url: String, path: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            view: Mutex::default(),
            news: Mutex::default(),
            stop: AtomicBool::new(false),
        });
        let (commands, receiver) = mpsc::sync_channel(16);
        let state = shared.clone();
        let worker = valid_url(&url)
            .then(|| {
                thread::Builder::new()
                    .name("draim-tasks".into())
                    .spawn(move || {
                        let _one_at_a_time = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
                        Worker::new(url, path, state).run(&receiver);
                    })
                    .ok()
            })
            .flatten()
            .map(|handle| handle.thread().clone());
        Self {
            shared,
            commands,
            worker,
        }
    }
    pub fn view(&self) -> Arc<View> {
        self.shared
            .view
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn take_news(&self) -> Vec<Task> {
        std::mem::take(&mut *self.shared.news.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub fn send(&self, command: Command) -> bool {
        let sent = self.worker.is_some() && self.commands.try_send(command).is_ok();
        if let Some(worker) = &self.worker {
            worker.unpark();
        }
        sent
    }
}
impl Drop for TaskClient {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.unpark();
        }
    }
}

pub fn valid_url(url: &str) -> bool {
    let host = url
        .strip_prefix("https://")
        .or_else(|| {
            url.strip_prefix("http://").filter(|rest| {
                let host = rest.split(':').next().unwrap_or_default();
                matches!(host, "127.0.0.1" | "localhost")
            })
        })
        .unwrap_or_default();
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':'))
}
fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).ok()?;
    Some(bytes)
}
fn request_id() -> Option<String> {
    let mut bytes = random::<16>()?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}
fn poll_delay() -> Duration {
    let spread = JITTER_SECONDS * 2000 + 1;
    let jitter = random::<8>().map_or(JITTER_SECONDS * 1000, |b| u64::from_le_bytes(b) % spread);
    Duration::from_millis((POLL_SECONDS - JITTER_SECONDS) * 1000 + jitter)
}
fn backoff(first: u64, failures: u32) -> Duration {
    let factor = 1u64 << failures.saturating_sub(1).min(10);
    Duration::from_secs((first * factor).min(BACKOFF_LIMIT))
}
fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = fs::remove_file(&temporary);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    let result = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| {
            drop(file);
            fs::rename(&temporary, path)
        });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
fn read_private(path: &Path) -> Option<Value> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

struct Worker {
    agent: ureq::Agent,
    url: String,
    path: PathBuf,
    shared: Arc<Shared>,
    session: Option<Session>,
    store: Store,
    writes: VecDeque<Write>,
    view: View,
    hold: Option<Instant>,
    poll_at: Instant,
    poll_failures: u32,
    write_at: Instant,
    write_failures: u32,
}
impl Worker {
    fn new(url: String, path: PathBuf, shared: Arc<Shared>) -> Self {
        let now = Instant::now();
        let mut worker = Self {
            agent: ureq::AgentBuilder::new()
                .timeout(TIMEOUT)
                .redirects(0)
                .user_agent("DraimHorizons tasks")
                .build(),
            url,
            path,
            shared,
            session: None,
            store: Store::default(),
            writes: VecDeque::new(),
            view: View::default(),
            hold: None,
            poll_at: now,
            poll_failures: 0,
            write_at: now,
            write_failures: 0,
        };
        worker.load();
        worker.publish();
        worker
    }
    fn load(&mut self) {
        let Some(saved) = read_private(&self.path).filter(|v| v["schema"] == 1) else {
            return;
        };
        let (Some(token), Some(player)) = (saved["token"].as_str(), saved["player"].as_str())
        else {
            return;
        };
        self.session = Some(Session {
            token: token.to_owned(),
            player: player.to_owned(),
        });
        if let Some(store) = Store::from_json(&saved["store"]) {
            self.store = store;
            self.view.loaded = true;
        }
        self.view.pinned = saved["pinned"].as_str().map(str::to_owned);
        self.writes = saved["writes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Write::from_json)
            .take(MAX_WRITES)
            .collect();
        self.view.stale = true;
    }
    fn save(&self) -> bool {
        let Some(session) = &self.session else {
            return true;
        };
        let value = json!({
            "schema": 1,
            "token": session.token,
            "player": session.player,
            "pinned": self.view.pinned,
            "writes": self.writes.iter().map(Write::to_json).collect::<Vec<_>>(),
            "store": self.store.to_json(),
        });
        write_private(&self.path, value.to_string().as_bytes()).is_ok()
    }
    fn publish(&mut self) {
        let pinned = self.view.pinned.as_deref();
        if pinned.is_some_and(|id| !self.store.task(id).is_some_and(Task::working)) {
            self.view.pinned = None;
        }
        self.view.linked = self.session.is_some();
        self.view.player = self
            .session
            .as_ref()
            .map(|s| s.player.clone())
            .unwrap_or_default();
        self.view.sending = self.writes.iter().map(|w| w.task.clone()).collect();
        self.view.tasks = self.store.tasks();
        self.view.claims = self.store.claims();
        self.view.salary = self.store.salary();
        *self.shared.view.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(self.view.clone());
    }
    fn commit(&mut self) -> bool {
        self.publish();
        let saved = self.save();
        if !saved {
            self.say(Message::NotSaved);
        }
        saved
    }
    fn say(&mut self, message: Message) {
        self.view.message = Some(message);
        self.publish();
    }
    fn run(&mut self, commands: &Receiver<Command>) {
        while !self.stopped() {
            while let Ok(command) = commands.try_recv() {
                self.command(command);
            }
            self.step();
            if !self.stopped() {
                thread::park_timeout(self.wait());
            }
        }
    }
    fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::Acquire)
    }
    fn wait(&self) -> Duration {
        if self.session.is_none() {
            return IDLE;
        }
        let mut next = self.poll_at;
        if !self.writes.is_empty() {
            next = next.min(self.write_at);
        }
        next.max(self.hold.unwrap_or(next))
            .saturating_duration_since(Instant::now())
    }
    fn held(&self) -> bool {
        self.hold.is_some_and(|until| until > Instant::now())
    }
    fn step(&mut self) {
        while !self.stopped()
            && !self.held()
            && self.session.is_some()
            && !self.writes.is_empty()
            && self.write_at <= Instant::now()
        {
            self.send_write();
        }
        if !self.stopped()
            && !self.held()
            && self.session.is_some()
            && self.poll_at <= Instant::now()
        {
            self.poll();
        }
    }
    fn command(&mut self, command: Command) {
        match command {
            Command::Link(code) => self.link(&code),
            Command::Unlink => self.unlink(),
            Command::Refresh => {
                self.poll_at = Instant::now();
                self.write_at = Instant::now();
            }
            Command::Pin(task) => {
                self.view.pinned = task;
                self.commit();
            }
            Command::Accept(task) => self.queue(Kind::Accept, task, json!({})),
            Command::Release(task) => self.queue(Kind::Release, task, json!({})),
            Command::Submit {
                task,
                amount,
                worked_seconds,
                note,
            } => {
                let mut body = json!({"amount": amount});
                if let Some(seconds) = worked_seconds {
                    body["worked_seconds"] = json!(seconds);
                }
                if !note.trim().is_empty() {
                    body["note"] = json!(note.trim());
                }
                self.queue(Kind::Submit, task, body);
            }
        }
    }
    fn queue(&mut self, kind: Kind, task: String, mut body: Value) {
        if self.session.is_none() {
            return;
        }
        if self.writes.len() >= MAX_WRITES || self.writes.iter().any(|w| w.task == task) {
            self.say(Message::Busy);
            return;
        }
        let Some(id) = request_id() else {
            self.say(Message::NotSaved);
            return;
        };
        body["request_id"] = json!(id);
        self.writes.push_back(Write { kind, task, body });
        self.view.message = None;
        if !self.commit() {
            self.writes.pop_back();
            self.publish();
            return;
        }
        if self.writes.len() == 1 {
            self.write_at = Instant::now();
        }
    }
    fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let mut request = self
            .agent
            .request(method, &format!("{}{path}", self.url))
            .set("Accept", "application/json");
        if let Some(session) = &self.session {
            request = request.set("Authorization", &format!("Bearer {}", session.token));
        }
        let result = match body {
            Some(body) => request
                .set("Content-Type", "application/json")
                .send_string(&body.to_string()),
            None => request.call(),
        };
        let response = match result {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(ureq::Error::Transport(_)) => return Reply::Down,
        };
        let status = response.status();
        let retry = response
            .header("Retry-After")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|seconds| Duration::from_secs(seconds.clamp(1, 3600)));
        match status {
            204 => return Reply::Empty,
            429 => return Reply::Wait(retry.unwrap_or(Duration::from_secs(60))),
            200 | 202 | 400..=499 => {}
            _ => return retry.map_or(Reply::Down, Reply::Wait),
        }
        let mut bytes = Vec::new();
        if response
            .into_reader()
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > MAX_BYTES
        {
            return Reply::Down;
        }
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
            return Reply::Down;
        };
        if status < 400 {
            return Reply::Json(value);
        }
        match value["error"]["code"].as_str() {
            Some(code) if !code.is_empty() => Reply::Refused(
                code.to_owned(),
                value["error"]["details"]["remaining"].as_u64(),
            ),
            _ => Reply::Down,
        }
    }
    fn forget(&mut self, message: Message) {
        if fs::remove_file(&self.path).is_err() && self.path.exists() {
            let _ = write_private(&self.path, b"{}");
        }
        self.session = None;
        self.store = Store::default();
        self.writes.clear();
        self.shared
            .news
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.view = View {
            message: Some(message),
            submitted: self.view.submitted,
            ..View::default()
        };
        self.poll_failures = 0;
        self.write_failures = 0;
        self.publish();
    }
    fn ended(&mut self, code: &str) -> bool {
        let ended = matches!(
            code,
            "invalid_token" | "token_revoked" | "link_required" | "worker_required"
        );
        if ended {
            self.forget(Message::Refused(code.to_owned(), None));
        }
        ended
    }
    fn link(&mut self, code: &str) {
        if self.session.is_some() {
            return;
        }
        if self.held() {
            self.say(Message::Refused("rate_limited".into(), None));
            return;
        }
        self.view.linking = true;
        self.view.message = None;
        self.publish();
        let reply = self.call("POST", "/v1/link", Some(&json!({"code": code.trim()})));
        self.view.linking = false;
        match reply {
            Reply::Json(value) => {
                let token = value["token"].as_str().filter(|t| {
                    (1..=4096).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_graphic())
                });
                let Some(token) = token else {
                    self.say(Message::LinkLost);
                    return;
                };
                let player: String = value["player"]
                    .as_str()
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .take(16)
                    .collect();
                self.session = Some(Session {
                    token: token.to_owned(),
                    player: player.clone(),
                });
                self.store = Store::default();
                self.poll_at = Instant::now();
                self.view.message = Some(Message::Linked(player));
                self.commit();
            }
            Reply::Refused(code, _) => self.say(Message::Refused(code, None)),
            Reply::Wait(time) => {
                self.hold = Some(Instant::now() + time);
                self.say(Message::Refused("rate_limited".into(), None));
            }
            Reply::Empty | Reply::Down => self.say(Message::LinkLost),
        }
    }
    fn unlink(&mut self) {
        if self.session.is_none() {
            return;
        }
        let gone = match self.call("DELETE", "/v1/session", None) {
            Reply::Empty => true,
            Reply::Refused(code, _) => matches!(code.as_str(), "invalid_token" | "token_revoked"),
            _ => false,
        };
        self.forget(if gone {
            Message::Unlinked
        } else {
            Message::UnlinkedOffline
        });
    }
    fn send_write(&mut self) {
        let Some(write) = self.writes.front() else {
            return;
        };
        let path = format!("/v1/tasks/{}/{}", escape(&write.task), write.kind.name());
        let (kind, task) = (write.kind, write.task.clone());
        match self.call("POST", &path, Some(&write.body)) {
            Reply::Json(value) => {
                let stored = self.store.put_task(&value["task"]).is_some()
                    && (kind != Kind::Submit || self.store.put_claim(&value["claim"]).is_some());
                if !stored {
                    self.write_failed(Message::BadResponse);
                    return;
                }
                self.view.message = Some(match kind {
                    Kind::Accept => Message::Accepted,
                    Kind::Release => Message::Released,
                    Kind::Submit => Message::Submitted,
                });
                if kind == Kind::Submit {
                    self.view.submitted += 1;
                }
                self.write_done();
            }
            Reply::Refused(code, remaining) => {
                if self.ended(&code) {
                    return;
                }
                self.view.message = Some(Message::Refused(code.clone(), remaining));
                if code == "task_not_found" {
                    self.evict(&task);
                } else {
                    self.reload(&task);
                }
                if self.session.is_some() {
                    self.write_done();
                }
            }
            Reply::Wait(time) => {
                self.hold = Some(Instant::now() + time);
                self.say(Message::Refused("rate_limited".into(), None));
            }
            Reply::Empty => self.write_failed(Message::BadResponse),
            Reply::Down => self.write_failed(Message::Offline),
        }
    }
    fn write_done(&mut self) {
        self.writes.pop_front();
        self.write_failures = 0;
        self.write_at = Instant::now();
        self.commit();
    }
    fn write_failed(&mut self, message: Message) {
        self.write_failures += 1;
        self.write_at = Instant::now() + backoff(WRITE_RETRY_SECONDS, self.write_failures);
        self.say(message);
    }
    fn evict(&mut self, task: &str) {
        let revision = self.store.task(task).map_or(0, |t| t.revision);
        self.store.remove_task(task, revision);
    }
    fn reload(&mut self, task: &str) {
        match self.call("GET", &format!("/v1/tasks/{}", escape(task)), None) {
            Reply::Json(value) => {
                self.store.put_task(&value);
            }
            Reply::Refused(code, _) if code == "task_not_found" => self.evict(task),
            Reply::Refused(code, _) => {
                self.ended(&code);
            }
            Reply::Wait(time) => self.hold = Some(Instant::now() + time),
            Reply::Empty | Reply::Down => {}
        }
    }
    fn poll(&mut self) {
        for _ in 0..MAX_PAGES {
            if self.stopped() {
                return;
            }
            let before = self.store.cursor().to_owned();
            let reply = if before.is_empty() {
                self.call("GET", "/v1/tasks", None)
            } else {
                let path = format!("/v1/changes?since={}", escape(&before));
                self.call("GET", &path, None)
            };
            let more = match reply {
                Reply::Json(value) if before.is_empty() => {
                    if self.store.snapshot(&value).is_none() {
                        self.poll_failed(Message::BadResponse);
                        return;
                    }
                    false
                }
                Reply::Json(value) => {
                    let Some(page) = self.store.changes(&value) else {
                        self.poll_failed(Message::BadResponse);
                        return;
                    };
                    let mut news = self.shared.news.lock().unwrap_or_else(|e| e.into_inner());
                    news.extend(page.news);
                    news.truncate(MAX_NEWS);
                    page.more && self.store.cursor() != before
                }
                Reply::Refused(code, _) if code == "cursor_expired" && !before.is_empty() => {
                    self.store.expire();
                    continue;
                }
                Reply::Refused(code, _) => {
                    if !self.ended(&code) {
                        self.poll_failed(Message::Refused(code, None));
                    }
                    return;
                }
                Reply::Wait(time) => {
                    self.hold = Some(Instant::now() + time);
                    self.view.stale = true;
                    self.publish();
                    return;
                }
                Reply::Empty => {
                    self.poll_failed(Message::BadResponse);
                    return;
                }
                Reply::Down => {
                    self.poll_failed(Message::Offline);
                    return;
                }
            };
            self.view.loaded = true;
            self.view.stale = false;
            self.view.synced = Some(Instant::now());
            if matches!(
                self.view.message,
                Some(Message::Offline | Message::BadResponse)
            ) && self.writes.is_empty()
            {
                self.view.message = None;
            }
            if self.store.cursor() == before {
                self.publish();
            } else {
                self.commit();
            }
            if !more {
                break;
            }
        }
        self.poll_failures = 0;
        self.poll_at = Instant::now() + poll_delay();
    }
    fn poll_failed(&mut self, message: Message) {
        self.poll_failures += 1;
        self.poll_at = Instant::now() + backoff(POLL_SECONDS, self.poll_failures);
        self.view.stale = true;
        self.say(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::fixtures::*;
    use std::{
        net::{TcpListener, TcpStream},
        sync::atomic::AtomicU64,
    };

    type Answer = (u16, &'static str, String);
    struct Server {
        url: String,
        seen: thread::JoinHandle<Vec<String>>,
    }
    fn receive(stream: &mut TcpStream) -> String {
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length: ")
                            .and_then(|n| n.trim().parse().ok())
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    return text;
                }
            }
            let n = stream.read(&mut buffer).unwrap();
            assert!(n > 0, "request ended early: {text}");
            bytes.extend_from_slice(&buffer[..n]);
        }
    }
    fn serve(answers: Vec<Answer>) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen = thread::spawn(move || {
            answers
                .into_iter()
                .map(|(status, headers, body)| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let request = receive(&mut stream);
                    if status != 0 {
                        write!(
                            stream,
                            "HTTP/1.1 {status} X\r\n{headers}Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .unwrap();
                    }
                    request
                })
                .collect()
        });
        Server { url, seen }
    }
    fn json_answer(status: u16, body: Value) -> Answer {
        (status, "", body.to_string())
    }
    fn refusal(status: u16, code: &str) -> Answer {
        json_answer(
            status,
            json!({"error": {"code": code, "message": "x", "details": {}}}),
        )
    }
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "draim-tasks-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("tasks.json")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn worker(url: &str, path: &Path) -> Worker {
        Worker::new(
            url.to_owned(),
            path.to_owned(),
            Arc::new(Shared {
                view: Mutex::default(),
                news: Mutex::default(),
                stop: AtomicBool::new(false),
            }),
        )
    }
    fn linked(url: &str, path: &Path, tasks: Vec<Value>) -> Worker {
        let mut w = worker(url, path);
        w.session = Some(Session {
            token: "secret-device-token".into(),
            player: "MarlBerry".into(),
        });
        w.store.snapshot(&snapshot("c1", tasks)).unwrap();
        w.poll_at = Instant::now() + IDLE;
        assert!(w.commit());
        w
    }
    fn link_answer() -> Answer {
        json_answer(
            200,
            json!({"token": "secret-device-token", "expires_at": "2027-01-31T12:00:00Z", "player": "MarlBerry"}),
        )
    }
    fn body(request: &str) -> Value {
        serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    #[test]
    fn linking_sends_only_the_code_and_then_loads_the_tasks_silently() {
        let dir = Temp::new();
        let server = serve(vec![
            link_answer(),
            json_answer(200, snapshot("c1", vec![task("42", 7)])),
        ]);
        let mut w = worker(&server.url, &dir.file());
        w.command(Command::Link(" ABCD-1234 ".into()));
        w.step();
        assert!(w.view.linked && w.view.loaded && !w.view.stale);
        assert_eq!(w.view.player, "MarlBerry");
        assert_eq!(w.view.tasks.len(), 1);
        assert!(w.shared.news.lock().unwrap().is_empty());
        let seen = server.seen.join().unwrap();
        assert!(seen[0].starts_with("POST /v1/link "));
        assert!(!seen[0].contains("Authorization"));
        assert_eq!(body(&seen[0]), json!({"code": "ABCD-1234"}));
        assert!(seen[1].starts_with("GET /v1/tasks "));
        assert!(seen[1].contains("Authorization: Bearer secret-device-token"));
    }
    #[test]
    fn without_a_link_nothing_is_requested() {
        let dir = Temp::new();
        let mut w = worker("http://127.0.0.1:1", &dir.file());
        w.command(Command::Refresh);
        w.command(Command::Accept("42".into()));
        w.step();
        assert_eq!(w.view.message, None);
        assert_eq!(w.wait(), IDLE);
        assert!(!dir.file().exists());
    }
    #[cfg(unix)]
    #[test]
    fn the_token_file_is_private_and_goes_away_with_the_link() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Temp::new();
        let server = serve(vec![(204, "", String::new())]);
        let mut w = linked(&server.url, &dir.file(), vec![]);
        let mode = fs::metadata(dir.file()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        w.command(Command::Unlink);
        assert_eq!(w.view.message, Some(Message::Unlinked));
        assert!(!w.view.linked && w.view.tasks.is_empty());
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
        assert!(server.seen.join().unwrap()[0].starts_with("DELETE /v1/session "));
    }
    #[test]
    fn a_lost_answer_is_retried_with_the_same_request_even_after_a_restart() {
        let dir = Temp::new();
        let mut reply = accepted("42", 9);
        reply["progress"]["my_pending"] = json!(1728);
        let server = serve(vec![
            (0, "", String::new()),
            (502, "", "<html>".into()),
            json_answer(
                202,
                json!({"task": reply, "claim": claim("cl9", "pending")}),
            ),
        ]);
        let mut w = linked(&server.url, &dir.file(), vec![accepted("42", 8)]);
        w.command(Command::Submit {
            task: "42".into(),
            amount: 1728,
            worked_seconds: None,
            note: "One full box".into(),
        });
        w.step();
        assert_eq!(w.view.message, Some(Message::Offline));
        assert!(w.view.sending.contains("42"));
        assert_eq!(w.view.submitted, 0);
        w.command(Command::Accept("42".into()));
        assert_eq!(w.view.message, Some(Message::Busy));
        w.write_at = Instant::now();
        w.step();
        assert_eq!(w.writes.len(), 1);
        drop(w);
        let mut w = worker(&server.url, &dir.file());
        w.poll_at = Instant::now() + IDLE;
        assert!(w.view.stale && w.view.sending.contains("42"));
        w.step();
        assert_eq!(w.view.message, Some(Message::Submitted));
        assert_eq!(w.view.submitted, 1);
        assert!(w.view.sending.is_empty());
        assert_eq!(w.view.tasks[0].progress.my_pending, 1728);
        assert_eq!(w.view.claims.len(), 1);
        let seen = server.seen.join().unwrap();
        let bodies: Vec<_> = seen.iter().map(|r| body(r)).collect();
        assert!(
            seen.iter()
                .all(|r| r.starts_with("POST /v1/tasks/42/submit "))
        );
        assert_eq!(bodies[0], bodies[1]);
        assert_eq!(bodies[0], bodies[2]);
        assert_eq!(bodies[0]["amount"], 1728);
        assert_eq!(bodies[0].get("worked_seconds"), None);
        assert_eq!(bodies[0]["request_id"].as_str().unwrap().len(), 36);
    }
    #[test]
    fn a_refused_write_is_dropped_and_the_task_read_again() {
        let dir = Temp::new();
        let mut fresh = accepted("42", 10);
        fresh["progress"]["remaining"] = json!(64);
        let mut refused = refusal(409, "amount_exceeds_remaining");
        refused.2 = json!({"error": {"code": "amount_exceeds_remaining", "message": "Only 64 items remain.", "details": {"remaining": 64}}}).to_string();
        let server = serve(vec![refused, json_answer(200, fresh)]);
        let mut w = linked(&server.url, &dir.file(), vec![accepted("42", 8)]);
        w.command(Command::Submit {
            task: "42".into(),
            amount: 100,
            worked_seconds: Some(60),
            note: String::new(),
        });
        w.step();
        assert!(w.writes.is_empty());
        assert_eq!(w.view.submitted, 0);
        assert_eq!(w.view.tasks[0].progress.remaining, 64);
        assert_eq!(
            w.view.message,
            Some(Message::Refused(
                "amount_exceeds_remaining".into(),
                Some(64)
            ))
        );
        let seen = server.seen.join().unwrap();
        assert_eq!(body(&seen[0])["worked_seconds"], 60);
        assert_eq!(body(&seen[0]).get("note"), None);
        assert!(seen[1].starts_with("GET /v1/tasks/42 "));
    }
    #[test]
    fn a_revoked_token_clears_everything_but_a_proxy_page_does_not() {
        let dir = Temp::new();
        let server = serve(vec![
            (403, "", "<html>blocked</html>".into()),
            (401, "", "{}".into()),
            refusal(401, "token_revoked"),
        ]);
        let mut w = linked(&server.url, &dir.file(), vec![accepted("42", 8)]);
        w.command(Command::Pin(Some("42".into())));
        for _ in 0..2 {
            w.poll_at = Instant::now();
            w.step();
            assert!(w.view.linked && w.view.stale);
            assert_eq!(w.view.pinned.as_deref(), Some("42"));
        }
        w.poll_at = Instant::now();
        w.step();
        assert!(!w.view.linked && w.view.tasks.is_empty() && w.view.pinned.is_none());
        assert!(!dir.file().exists());
        server.seen.join().unwrap();
    }
    #[test]
    fn pages_are_drained_announced_and_an_expired_cursor_reloads_silently() {
        let dir = Temp::new();
        let server = serve(vec![
            json_answer(
                200,
                changes(
                    "c2",
                    true,
                    vec![json!({"id": "e1", "type": "task.created", "task": task("43", 1)})],
                ),
            ),
            json_answer(200, changes("c3", false, vec![])),
            refusal(410, "cursor_expired"),
            json_answer(200, snapshot("c9", vec![task("50", 1)])),
        ]);
        let mut w = linked(&server.url, &dir.file(), vec![]);
        w.poll_at = Instant::now();
        w.step();
        assert_eq!(w.store.cursor(), "c3");
        assert_eq!(w.shared.news.lock().unwrap().len(), 1);
        w.shared.news.lock().unwrap().clear();
        w.poll_at = Instant::now();
        w.step();
        assert_eq!(w.store.cursor(), "c9");
        assert_eq!(w.view.tasks[0].id, "50");
        assert!(w.shared.news.lock().unwrap().is_empty());
        let seen = server.seen.join().unwrap();
        assert!(seen[0].starts_with("GET /v1/changes?since=c1 "));
        assert!(seen[1].starts_with("GET /v1/changes?since=c2 "));
        assert!(seen[3].starts_with("GET /v1/tasks "));
    }
    #[test]
    fn a_failed_poll_keeps_the_cursor_and_the_shown_tasks() {
        let dir = Temp::new();
        let server = serve(vec![
            (500, "", String::new()),
            json_answer(
                200,
                json!({"cursor": "c2", "has_more": false, "events": [{"id": "e1", "type": "task.updated", "task": {}}]}),
            ),
        ]);
        let mut w = linked(&server.url, &dir.file(), vec![task("42", 7)]);
        for message in [Message::Offline, Message::BadResponse] {
            w.poll_at = Instant::now();
            w.step();
            assert_eq!(w.view.message, Some(message));
            assert_eq!(w.store.cursor(), "c1");
            assert_eq!(w.view.tasks.len(), 1);
            assert!(w.view.stale);
        }
        assert!(w.wait() > Duration::from_secs(60));
        server.seen.join().unwrap();
    }
    #[test]
    fn a_rate_limit_holds_every_request_for_the_given_time() {
        let dir = Temp::new();
        let server = serve(vec![(429, "Retry-After: 120\r\n", String::new())]);
        let mut w = linked(&server.url, &dir.file(), vec![task("42", 7)]);
        w.command(Command::Accept("42".into()));
        w.step();
        w.command(Command::Refresh);
        w.step();
        assert_eq!(w.writes.len(), 1);
        assert!(w.wait() > Duration::from_secs(110));
        assert_eq!(server.seen.join().unwrap().len(), 1);
    }
    #[test]
    fn the_pin_goes_when_the_work_ends() {
        let dir = Temp::new();
        let mut done = accepted("42", 9);
        done["state"] = json!("completed");
        let server = serve(vec![json_answer(
            200,
            changes(
                "c2",
                false,
                vec![json!({"id": "e1", "type": "task.updated", "task": done})],
            ),
        )]);
        let mut w = linked(
            &server.url,
            &dir.file(),
            vec![accepted("42", 8), task("7", 1)],
        );
        w.command(Command::Pin(Some("7".into())));
        assert_eq!(w.view.pinned, None);
        w.command(Command::Pin(Some("42".into())));
        assert_eq!(w.view.pinned.as_deref(), Some("42"));
        w.poll_at = Instant::now();
        w.step();
        assert_eq!(w.view.pinned, None);
        assert_eq!(read_private(&dir.file()).unwrap()["pinned"], Value::Null);
        server.seen.join().unwrap();
    }
    #[test]
    fn nothing_is_sent_when_the_request_cannot_be_saved_first() {
        let dir = Temp::new();
        let mut w = linked("http://127.0.0.1:1", &dir.file(), vec![task("42", 7)]);
        w.path = dir.file().join("not-a-directory");
        w.command(Command::Accept("42".into()));
        assert_eq!(w.view.message, Some(Message::NotSaved));
        assert!(w.writes.is_empty() && w.view.sending.is_empty());
    }
    #[test]
    fn only_https_or_this_computer_is_accepted() {
        for good in [
            "https://tasks.azael.moe",
            "http://127.0.0.1:8080",
            "http://localhost:1",
        ] {
            assert!(valid_url(good), "{good}");
        }
        for bad in [
            "http://tasks.azael.moe",
            "http://127.0.0.1.evil.example",
            "http://127.0.0.1:1@evil.example",
            "https://",
            "https://a.example/path",
            "https://user@a.example",
            "",
        ] {
            assert!(!valid_url(bad), "{bad}");
        }
    }
    #[test]
    fn request_ids_are_version_four_uuids() {
        let (a, b) = (request_id().unwrap(), request_id().unwrap());
        assert_ne!(a, b);
        assert_eq!(a.as_bytes()[14], b'4');
        assert!(matches!(a.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        for _ in 0..50 {
            let delay = poll_delay().as_secs_f32();
            assert!((40.0..=50.0).contains(&delay));
        }
        assert_eq!(escape("a b/ю"), "a%20b%2F%D1%8E");
        assert_eq!(backoff(45, 1).as_secs(), 45);
        assert_eq!(backoff(45, 40).as_secs(), 300);
    }
    #[test]
    fn pairing_codes_are_not_printed() {
        assert!(!format!("{:?}", Command::Link("ABCD".into())).contains("ABCD"));
    }
    #[test]
    fn the_client_works_through_its_thread_and_stops_when_dropped() {
        let dir = Temp::new();
        let server = serve(vec![
            link_answer(),
            json_answer(200, snapshot("c1", vec![task("42", 7)])),
        ]);
        let client = TaskClient::start(server.url.clone(), dir.file());
        assert!(client.send(Command::Link("ABCD".into())));
        let end = Instant::now() + Duration::from_secs(10);
        while !client.view().loaded && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(client.view().tasks.len(), 1);
        let shared = Arc::downgrade(&client.shared);
        drop(client);
        while shared.upgrade().is_some() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(shared.upgrade().is_none());
        server.seen.join().unwrap();
    }
}
