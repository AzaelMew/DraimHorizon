//! Public key edges share the selected placement with the native schematic menu.
use crate::schematic_places as model;
use mod_api::ClientHost;
use std::{io::{Read, Write}, path::PathBuf, sync::{Mutex, mpsc}};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub loaded: bool,
    pub list: Vec<model::Placement>,
    pub active: Option<usize>,
}
#[derive(Default)]
struct State {
    path: Option<PathBuf>, places: Places, revision: u64,
    keys: [bool; 10], owner: Option<(u128, u64)>,
    pending: Option<mpsc::Receiver<Result<(u64, Places), String>>>,
    error: Option<String>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}
fn path(host: &dyn ClientHost) -> PathBuf {
    crate::data_storage::settings_data_dir(|| host.instance_dir().join("sunrise-mods/.sunrise-mod-data/draimhorizon")).join("schematic_places")
}
fn decode(raw: &str) -> Result<Places, String> {
    let list = model::decode(raw);
    if raw.lines().filter(|l| !l.trim().is_empty()).count() != list.len() {
        return Err("Invalid schematic placements; the original file was preserved.".into());
    }
    let list = list.into_iter().map(|mut p| { p.scope = model::stable_world(&p.scope); p }).collect();
    Ok(Places { loaded: true, list, active: None })
}
fn read(path: &std::path::Path) -> Result<String, String> {
    let mut raw = String::new();
    match std::fs::File::open(path) {
        Ok(file) => { file.take(262145).read_to_string(&mut raw).map_err(|e| e.to_string())?; }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    if raw.len() > 262144 { return Err("Schematic placement file exceeds the size limit.".into()); }
    Ok(raw)
}
/// Native menu reads and edits invalidate older worker results.
pub fn with_places<T>(path: PathBuf, raw: Option<String>, f: impl FnOnce(&mut Places) -> T) -> T {
    state(|s| {
        if s.path.as_ref() != Some(&path) {
            s.path = Some(path); s.places = Places::default(); s.revision = s.revision.wrapping_add(1);
        }
        if !s.places.loaded {
            match decode(raw.as_deref().unwrap_or("")) {
                Ok(p) => s.places = p,
                Err(e) => s.error = Some(e),
            }
        }
        let before = s.places.clone();
        let result = f(&mut s.places);
        if s.places != before { s.revision = s.revision.wrapping_add(1); }
        result
    })
}
const KEYS: [&str; 10] = [
    "schematic_toggle", "schematic_remove", "schematic_rotate", "schematic_here",
    "schematic_forward", "schematic_back", "schematic_left", "schematic_right",
    "schematic_up_down", "schematic_down",
];
pub fn reset() { state(|s| { s.keys = [false; 10]; s.owner = None; }); }
pub fn command(host: &mut dyn ClientHost, invocation: &mod_api::CommandInvocation) -> Option<i32> {
    let args = invocation.arguments.iter().find_map(|arg| match &arg.value {
        mod_api::CommandArgumentValue::String(value) if arg.name == "args" => Some(value.as_str()), _ => None,
    }).unwrap_or("");
    let server = host.client_session().client_server().and_then(|s| s.address)?;
    let dimension = host.local_player()?.dimension(host)?.to_string();
    let scope = format!("{server}#{dimension}");
    let selected = args.trim().parse::<usize>().ok().and_then(|n| n.checked_sub(1));
    let lines = state(|s| {
        if !s.places.loaded { return vec!["Placements are loading. Try again after joining the world.".to_owned()]; }
        let visible: Vec<_> = s.places.list.iter().enumerate()
            .filter(|(_, p)| p.scope == scope).map(|(i, p)| (i, p.file.clone())).collect();
        if let Some((index, _)) = selected.and_then(|i| visible.get(i)) {
            s.places.active = Some(*index); s.revision = s.revision.wrapping_add(1);
        }
        visible.into_iter().enumerate().map(|(i, (index, file))| {
            format!("{} {}. {}", if s.places.active == Some(index) { "*" } else { " " }, i + 1, file)
        }).collect::<Vec<_>>()
    });
    let l = crate::public_chat::settings(host).language;
    let help = l.text("Выбор предпросмотра: /horizonschematic <номер>. Клавиши настраиваются в управлении.",
        "Select a preview with /horizonschematic <number>. Bind its keys in Controls.");
    let _ = host.chat_line(mod_api::Text::literal(help));
    for line in lines { let _ = host.chat_line(mod_api::Text::literal(line)); }
    Some(1)
}
fn edges(previous: &mut [bool; 10], current: [bool; 10], playing: bool) -> [bool; 10] {
    let fresh = std::array::from_fn(|i| playing && current[i] && !previous[i]);
    *previous = current;
    fresh
}
fn edit(p: &mut Places, scope: &str, fresh: [bool; 10], feet: [i32; 3], yaw: f32, shift: bool) -> bool {
    let Some(index) = p.active.filter(|i| p.list.get(*i).is_some_and(|pl| pl.scope == scope)) else { return false; };
    let pl = &mut p.list[index];
    let shown = pl.visible;
    if fresh[0] { pl.visible = !pl.visible; }
    if shown {
        if fresh[2] { pl.rotation = pl.rotation / 4 * 4 + (pl.rotation % 4 + 1) % 4; }
        if fresh[3] { pl.origin = feet; }
        let up = if fresh[8] { if shift { -1 } else { 1 } } else { 0 } - i32::from(fresh[9]);
        pl.origin = model::nudge(pl.origin, yaw, i32::from(fresh[4]) - i32::from(fresh[5]),
            i32::from(fresh[7]) - i32::from(fresh[6]), up);
    }
    if fresh[1] { p.list.remove(index); p.active = None; }
    true
}
pub fn tick(host: &mut dyn ClientHost) {
    let path = path(host);
    let current = host.local_player().map(|p| (p.uuid(), p.entity().epoch().get()));
    let playing = host.on("draimhorizon") && host.playing() && host.window_focused()
        && host.is_mouse_grabbed() && !host.is_paused() && !host.reload_overlay_visible()
        && host.mod_screen().is_none() && host.observed_screen_id().is_none();
    let keys = KEYS.map(|id| host.mod_key_mapping("draimhorizon", id).ok()
        .and_then(|k| k.is_down(host).ok()).unwrap_or(false));
    let fresh = state(|s| {
        if s.path.as_ref() != Some(&path) {
            s.path = Some(path.clone()); s.places = Places::default(); s.revision = s.revision.wrapping_add(1);
        }
        if s.owner != current { s.owner = current; s.keys = keys; s.revision = s.revision.wrapping_add(1); }
        let fresh = edges(&mut s.keys, keys, playing);
        if let Some(rx) = &s.pending {
            match rx.try_recv() {
                Ok(Ok((revision, places))) => {
                    if revision == s.revision { s.places = places; s.revision = s.revision.wrapping_add(1); }
                    s.pending = None;
                }
                Ok(Err(e)) => { s.pending = None; s.error = Some(e); }
                Err(mpsc::TryRecvError::Disconnected) => { s.pending = None; s.error = Some("Placement worker stopped.".into()); }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        fresh
    });
    if let Some(error) = state(|s| s.error.take()) {
        let _ = host.chat_line(mod_api::Text::literal(error)); return;
    }
    if !playing { return; }
    let Some(player) = host.local_player() else { return; };
    let Some(server) = host.client_session().client_server().and_then(|s| s.address) else { return; };
    let Some(dimension) = player.dimension(host) else { return; };
    let scope = format!("{server}#{dimension}");
    let Some(position) = player.entity().position(host) else { return; };
    let mut feet = position.map(|x| x.floor().clamp(i32::MIN as f64, i32::MAX as f64) as i32);
    let block = player.level(host).and_then(|l| l.block_state(host, feet))
        .and_then(|b| host.block_state_string(b));
    if block.as_deref().is_some_and(|b| b.starts_with("minecraft:farmland") || b.starts_with("minecraft:dirt_path"))
        && position[1] - f64::from(feet[1]) > 0.8 { feet[1] = feet[1].saturating_add(1); }
    let Some(yaw) = crate::frame_bridge::snapshot(host).map(|s| s.yaw) else { return; };
    let shift = player.is_secondary_use_active(host) == Some(true);
    let job = state(|s| {
        if s.pending.is_some() { return None; }
        let mut next = s.places.clone();
        if next.loaded && (!fresh.iter().any(|k| *k) || !edit(&mut next, &scope, fresh, feet, yaw, shift)) { return None; }
        Some((s.revision, s.places.clone(), next))
    });
    let Some((revision, before, next)) = job else { return; };
    let (tx, rx) = mpsc::sync_channel(1);
    let result = std::thread::Builder::new().name("draimhorizon-schematic-keys".into()).spawn(move || {
        let work = (|| {
            let raw = read(&path)?;
            if !before.loaded { return decode(&raw); }
            if model::encode(&decode(&raw)?.list) != model::encode(&before.list) {
                return Err("Schematic placements changed outside this editor; reopen the preview before retrying.".into());
            }
            // Native menu edits take this same mutex. Check and replace together
            // so an old key job cannot overwrite a newer menu selection or edit.
            state(|s| -> Result<(), String> {
                if s.revision != revision { return Err("Placement edit superseded.".into()); }
                let pending = path.with_extension(format!("{}.pending", std::process::id()));
                let result = (|| {
                    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&pending)?;
                    file.write_all(model::encode(&next.list).as_bytes())?;
                    file.sync_all()
                })();
                if let Err(e) = result { let _ = std::fs::remove_file(&pending); return Err(e.to_string()); }
                if let Err(e) = std::fs::rename(&pending, &path) {
                    let _ = std::fs::remove_file(pending); return Err(e.to_string());
                }
                Ok(())
            })?;
            Ok(next)
        })();
        let _ = tx.send(work.map(|p| (revision, p)));
    });
    if result.is_ok() { state(|s| s.pending = Some(rx)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Places {
        Places { loaded: true, active: Some(0), list: vec![model::Placement {
            scope: "server#dim".into(), file: "house".into(), origin: [0; 3], rotation: 8, visible: true,
        }] }
    }
    #[test]
    fn movement_preserves_mirror_and_only_edits_the_selected_world() {
        let mut p = sample();
        let mut keys = [false; 10]; keys[2] = true; keys[4] = true; keys[8] = true;
        assert!(!edit(&mut p, "other#dim", keys, [9; 3], 0.0, false));
        assert!(edit(&mut p, "server#dim", keys, [9; 3], 0.0, true));
        assert_eq!(p.list[0].rotation, 9);
        assert_eq!(p.list[0].origin, [0, -1, 1]);
        p.list[0].visible = false;
        edit(&mut p, "server#dim", keys, [9; 3], 0.0, true);
        assert_eq!(p.list[0].origin, [0, -1, 1]);
    }
    #[test]
    fn held_keys_do_not_repeat_or_replay_after_a_screen() {
        let mut old = [false; 10]; let mut pressed = old; pressed[0] = true;
        assert!(edges(&mut old, pressed, true)[0]);
        assert!(!edges(&mut old, pressed, true)[0]);
        edges(&mut old, [false; 10], false);
        edges(&mut old, pressed, false);
        assert!(!edges(&mut old, pressed, true)[0]);
    }
}
