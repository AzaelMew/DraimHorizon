use crate::{experimental as model, language::Language};
use mod_api::{BlockKey, ChunkSnapshot, ClientHost, HudMode, Text, WorldDepth, WorldDrawContext, WorldLine};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

const ID: &str = "draimhorizon";
const RESCAN: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status { Off, Preparing, OffAfterWorldChange, Reading, Result(usize) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark { position: [i32; 3], kind: u8, block: BlockKey }

struct Query { player: [f64; 3], chunks: Vec<((i32, i32), ChunkSnapshot)>, table: HashMap<BlockKey, u8> }

struct State {
    loaded: bool,
    loader: Option<mpsc::Receiver<model::Preferences>>,
    prefs: model::Preferences,
    active: bool,
    scope: String,
    worker: Option<mpsc::Receiver<Vec<Mark>>>,
    requested: Option<(String, String, (i32, i32), u16)>,
    marks: Vec<Mark>,
    last: Instant,
    status: Status,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| State {
        loaded: false,
        loader: None,
        prefs: model::Preferences::default(),
        active: false,
        scope: String::new(),
        worker: None,
        requested: None,
        marks: Vec::new(),
        last: Instant::now() - RESCAN,
        status: Status::Off,
    }))
}

fn path(host: &dyn ClientHost) -> PathBuf {
    crate::data_storage::settings_data_dir(|| host.instance_dir().join("sunrise-mods/.sunrise-mod-data").join(ID)).join("ore_experiment")
}

fn decode(raw: &str) -> model::Preferences {
    let mut prefs = model::Preferences::decode(raw.trim()).unwrap_or_default();
    prefs.prediction = false;
    prefs
}

pub fn settings() -> Option<model::Preferences> {
    state(|s| s.loaded.then_some(s.prefs))
}

pub fn configure(prefs: model::Preferences) {
    let mut prefs = prefs.normalized();
    prefs.prediction = false;
    state(|s| {
        s.prefs = prefs;
        s.loaded = true;
        s.loader = None;
        s.worker = None;
        s.requested = None;
        s.marks.clear();
        if !prefs.allowed {
            s.active = false;
            s.status = Status::Off;
        }
    });
}

pub fn encode(prefs: model::Preferences) -> String {
    let mut prefs = prefs.normalized();
    prefs.prediction = false;
    prefs.encode()
}

pub fn status(language: Language) -> String {
    match state(|s| s.status) {
        Status::Off => language.text("Подсветка выключена", "Highlight off").into(),
        Status::Preparing => language.text("Подготовка подсветки…", "Preparing highlight…").into(),
        Status::OffAfterWorldChange => language.text("Подсветка выключена после смены мира", "Highlight turned off after world change").into(),
        Status::Reading => language.text("Чтение загруженных чанков…", "Reading loaded chunks…").into(),
        Status::Result(blocks) => match language {
            Language::Russian => format!("Загруженные чанки: {blocks} блоков · O — выключить"),
            Language::English => format!("Loaded chunks: {blocks} blocks · O — turn off"),
        },
    }
}

pub fn reset() {
    state(|s| {
        s.active = false;
        s.worker = None;
        s.requested = None;
        s.marks.clear();
        s.scope.clear();
        s.status = Status::Off;
    });
}

fn scan(query: Query) -> Vec<Mark> {
    let mut marks = Vec::new();
    for ((cx, cz), chunk) in &query.chunks {
        for index in 0..chunk.section_count() {
            let base = chunk.min_y() + index as i32 * 16;
            if f64::from(base + 15) < query.player[1] - model::RANGE || f64::from(base) > query.player[1] + model::RANGE { continue; }
            let Some(section) = chunk.section(index) else { continue; };
            if section.is_empty() || section.uniform_block().is_some_and(|state| !query.table.contains_key(&state.block())) { continue; }
            for ly in 0..16u8 {
                for lz in 0..16u8 {
                    for lx in 0..16u8 {
                        let Some(state) = section.block_state(lx, ly, lz) else { continue; };
                        let block = state.block();
                        if let Some(kind) = query.table.get(&block) {
                            marks.push(Mark { position: [cx * 16 + i32::from(lx), base + i32::from(ly), cz * 16 + i32::from(lz)], kind: *kind, block });
                        }
                    }
                }
            }
        }
    }
    let nearest = model::nearest(
        marks.iter().map(|m| model::Mark { position: m.position, kind: m.kind, predicted: false }).collect(),
        query.player,
    );
    nearest.into_iter().filter_map(|n| marks.iter().find(|m| m.position == n.position).copied()).collect()
}

fn poll_settings(host: &dyn ClientHost) {
    let path = state(|s| (!s.loaded && s.loader.is_none()).then_some(())).map(|()| path(host));
    state(|s| {
        if let Some(path) = path {
            let (sender, receiver) = mpsc::sync_channel(1);
            if std::thread::Builder::new().name("draimhorizon-ore-settings".into()).spawn(move || {
                let raw = std::fs::read_to_string(path).unwrap_or_default();
                let _ = sender.send(if raw.len() > 4096 { model::Preferences::default() } else { decode(&raw) });
            }).is_ok() {
                s.loader = Some(receiver);
            }
        }
        if let Some(receiver) = &s.loader {
            match receiver.try_recv() {
                Ok(prefs) => { s.prefs = prefs; s.loaded = true; s.loader = None; }
                Err(mpsc::TryRecvError::Disconnected) => s.loader = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    });
}

fn toggle(host: &mut dyn ClientHost) {
    let language = crate::public_chat::state(|s| s.settings.language);
    let Some(prefs) = settings() else { return; };
    if !prefs.allowed {
        let _ = host.chat_line(Text::literal(language.text(
            "[Эксперименты] Сначала разрешите подсветку руд в J → Эксперименты.",
            "[Experiments] First allow ore highlighting in J → Experiments.",
        )));
        return;
    }
    let on = state(|s| {
        s.active = !s.active;
        s.worker = None;
        s.requested = None;
        s.marks.clear();
        s.status = if s.active { Status::Preparing } else { Status::Off };
        s.active
    });
    let _ = host.chat_line(Text::literal(if on {
        language.text("[Эксперименты] Подсветка руд включена.", "[Experiments] Ore highlight on.")
    } else {
        language.text("[Эксперименты] Подсветка руд выключена.", "[Experiments] Ore highlight off.")
    }));
}

pub fn tick(host: &mut dyn ClientHost) {
    if !host.on(ID) { reset(); return; }
    poll_settings(&*host);
    if host.mod_key_mapping(ID, "ore_experiment").ok().and_then(|key| key.consume_click(host).ok()).unwrap_or(false) && host.playing() {
        toggle(host);
    }
    let Some(player) = host.local_player() else { reset(); return; };
    let (Some(position), Some(dimension), Some(level)) = (
        player.entity().position(&*host),
        player.dimension(&*host).map(|d| d.to_string()),
        player.level(&*host),
    ) else { return; };
    let address = host.client_session().client_server().and_then(|server| server.address.map(str::to_ascii_lowercase)).unwrap_or_default();
    let scope = format!("{address}#{:032x}", player.uuid());
    let center = ((position[0].floor() as i32).div_euclid(16), (position[2].floor() as i32).div_euclid(16));
    let request = state(|s| {
        if let Some(receiver) = &s.worker {
            match receiver.try_recv() {
                Ok(marks) => {
                    s.status = Status::Result(marks.len());
                    s.marks = marks;
                    s.worker = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => s.worker = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if !s.scope.is_empty() && s.scope != scope {
            s.active = false;
            s.worker = None;
            s.requested = None;
            s.marks.clear();
            s.status = Status::OffAfterWorldChange;
        }
        s.scope = scope.clone();
        if !s.active || !s.prefs.allowed || s.worker.is_some() { return None; }
        let key = (scope.clone(), dimension.clone(), center, s.prefs.ores);
        if s.requested.as_ref() == Some(&key) && s.last.elapsed() < RESCAN { return None; }
        if s.requested.as_ref().is_none_or(|r| r.0 != key.0 || r.1 != key.1 || r.3 != key.3) { s.marks.clear(); }
        Some((key, s.prefs))
    });
    let Some((key, prefs)) = request else { return; };
    let mut table = HashMap::new();
    for (kind, ore) in model::ORES.iter().enumerate() {
        if !prefs.includes(kind) { continue; }
        for id in ore.blocks {
            if let Some(block) = host.block_key(id) { table.insert(block, kind as u8); }
        }
    }
    let chunks: Vec<_> = (-model::SCAN_CHUNKS..=model::SCAN_CHUNKS)
        .flat_map(|z| (-model::SCAN_CHUNKS..=model::SCAN_CHUNKS).map(move |x| (center.0 + x, center.1 + z)))
        .filter_map(|at| host.chunk(level, [at.0, at.1]).and_then(|chunk| chunk.snapshot(&*host)).map(|snapshot| (at, snapshot)))
        .collect();
    let query = Query { player: position, chunks, table };
    let (sender, receiver) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new().name("draimhorizon-ore-scan".into())
        .spawn(move || { let _ = sender.send(scan(query)); }).is_ok();
    state(|s| {
        if spawned && s.active && s.scope == key.0 {
            s.worker = Some(receiver);
            s.requested = Some(key);
            s.last = Instant::now();
            s.status = Status::Reading;
        }
    });
}

pub fn submit(host: &dyn ClientHost, draw: &mut dyn WorldDrawContext) {
    if !host.on(ID) || host.hud_mode() != HudMode::AllVisible { return; }
    let marks = state(|s| if s.active && s.prefs.allowed { s.marks.clone() } else { Vec::new() });
    if marks.is_empty() { return; }
    let Some(player) = host.local_player() else { return; };
    let (Some(position), Some(level)) = (player.entity().position(host), player.level(host)) else { return; };
    let mut lines = Vec::new();
    for mark in marks {
        let at = mark.position;
        let distance = (0..3).map(|i| (f64::from(at[i]) + 0.5 - position[i]).powi(2)).sum::<f64>();
        if distance > model::RANGE * model::RANGE { continue; }
        if level.block_state(host, at).is_none_or(|state| state.block() != mark.block) { continue; }
        let color = 0xe0000000 | model::ORES[usize::from(mark.kind)].color;
        for (start, end) in model::edges(&model::Mark { position: at, kind: mark.kind, predicted: false }) {
            lines.push(WorldLine::new(start, end, color, 1.5, WorldDepth::ThroughWalls));
        }
    }
    if !lines.is_empty() { let _ = draw.lines(&lines); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sunrise_settings_never_enable_seed_prediction() {
        let raw = model::Preferences { allowed: true, prediction: true, prediction_radius: 2, ores: 5, selected: 1 }.encode();
        let prefs = decode(&raw);
        assert!(prefs.allowed && !prefs.prediction && prefs.ores == 5);
        assert!(!model::Preferences::decode(&encode(prefs)).unwrap().prediction);
        assert_eq!(decode("garbage"), model::Preferences::default());
    }
}
