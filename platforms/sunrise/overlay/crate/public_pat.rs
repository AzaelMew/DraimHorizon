//! The pat gesture on the public Sunrise path: the Pat key, the aimed player, the relay event and
//! the arms the public humanoid and hand listeners draw. Rules and bounds live in patting.rs. A pat
//! never attacks, uses an item or sends chat; without a relay peer it stays a local animation.
use crate::{
    client_state,
    language::Language,
    pat::{self, Arm, Model},
    patting as rules, relay_dispatch,
    relay_types::Peer,
};
use mod_api::{ClientHost, CrosshairTarget, LivingRef, MainHand, Text};
use std::{
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const ID: &str = "draimhorizon";

struct State {
    started: Instant,
    patter: rules::Patter,
    receiver: rules::Receiver,
    inbox: rules::Inbox,
    scope: String,
    generation: u64,
    ids: u64,
    published: bool,
    names: Vec<(u128, String)>,
    own: Option<(u128, bool)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(|| State {
        started: Instant::now(),
        patter: rules::Patter::default(),
        receiver: rules::Receiver::default(),
        inbox: rules::Inbox::default(),
        scope: String::new(),
        generation: 0,
        ids: wall() ^ u64::from(std::process::id()).rotate_left(32),
        published: false,
        names: Vec::new(),
        own: None,
    }))
}

fn now(s: &State) -> u64 {
    s.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

fn wall() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}

fn setting(host: &dyn ClientHost, key: &str) -> Option<String> {
    let dir = crate::data_storage::settings_data_dir(|| {
        host.instance_dir()
            .join("sunrise-mods/.sunrise-mod-data")
            .join(ID)
    });
    std::fs::read_to_string(dir.join(key))
        .ok()
        .map(|v| v.trim().to_owned())
}

fn tab(host: &dyn ClientHost) -> Vec<(u128, String)> {
    let mut rows = Vec::new();
    if let Ok(Some(list)) = host.client_session().client_tab_list() {
        let _ = list.visit_entries(&mut |entry| {
            rows.push((entry.uuid(), entry.name().to_owned()));
            std::ops::ControlFlow::Continue(())
        });
    }
    rows
}

fn trust(peer: &Peer, tab: &[(u128, String)]) -> rules::Trust {
    let listed = tab
        .iter()
        .any(|(uuid, name)| *uuid == peer.uuid && name.eq_ignore_ascii_case(&peer.name));
    client_state::state(|c| {
        let unique = c.peers.iter().filter(|p| p.uuid == peer.uuid).count() == 1;
        let pinned = c.pins.as_ref().and_then(|p| p.get(&c.scope, peer.uuid));
        let friend = c
            .party
            .as_ref()
            .is_some_and(|p| p.friends().iter().any(|f| f.uuid == peer.uuid));
        rules::trust(friend, pinned, &peer.code, listed, unique)
    })
}

/// A pat frame from the relay, applied on the next tick.
pub fn receive(peer: &Peer, body: &str, tab: &[(u128, String)]) {
    let trust = trust(peer, tab);
    let Some((_, name)) = tab
        .iter()
        .find(|(uuid, name)| *uuid == peer.uuid && name.eq_ignore_ascii_case(&peer.name))
    else {
        return;
    };
    state(|s| {
        let generation = s.generation;
        s.inbox.push(rules::Inbound {
            sender: peer.uuid,
            name: name.clone(),
            trust,
            body: body.to_owned(),
            generation,
        })
    });
}

fn conditions(host: &dyn ClientHost, connected: bool) -> rules::Conditions {
    let player = host.local_player();
    let living = player.map(|p| LivingRef::new(p.entity()));
    rules::Conditions {
        enabled: host.on(ID),
        playing: host.playing() && host.observed_screen_id().is_none() && host.window_focused(),
        connected,
        alive: living
            .and_then(|l| l.health(host))
            .is_some_and(|h| h > 0.0),
        spectator: player.and_then(|p| p.is_spectator(host)).unwrap_or(false),
        using_item: living
            .and_then(|l| l.used_item_hand(host))
            .is_some(),
    }
}

/// The other listed player under the crosshair within reach.
fn aimed(host: &dyn ClientHost, own: u128, tab: &[(u128, String)]) -> Option<u128> {
    let Some(CrosshairTarget::Entity { entity, point }) = host.crosshair_target() else {
        return None;
    };
    let eye = host.camera()?.position;
    let distance = ((point[0] - eye[0]).powi(2) + (point[1] - eye[1]).powi(2) + (point[2] - eye[2]).powi(2)).sqrt();
    let name = entity.name(host)?;
    let uuid = tab
        .iter()
        .find(|(_, listed)| listed.eq_ignore_ascii_case(&name))
        .map(|(uuid, _)| *uuid)?;
    rules::valid_target(
        own,
        &rules::Candidate {
            uuid,
            distance,
            before_block: true,
            listed: true,
        },
    )
    .then_some(uuid)
}

fn destination(uuid: u128, tab: &[(u128, String)]) -> Option<String> {
    let peer = client_state::state(|c| {
        if !c.connected || uuid == c.own {
            return None;
        }
        c.peers.iter().find(|p| p.uuid == uuid).cloned()
    })?;
    (trust(&peer, tab) != rules::Trust::Untrusted).then_some(peer.code)
}

fn language(host: &dyn ClientHost) -> Language {
    crate::public_chat::settings(host).language
}

fn press(host: &mut dyn ClientHost, own: u128, dimension: &str, tab: &[(u128, String)]) {
    let Some(target) = aimed(&*host, own, tab) else {
        let text = language(&*host).text("Рядом нет игрока под прицелом", "No player in reach");
        let _ = host.set_overlay_message(Text::literal(text), false);
        return;
    };
    if !state(|s| {
        let t = now(s);
        s.patter.try_start(t)
    }) {
        return;
    }
    let Some(code) = destination(target, tab) else {
        return;
    };
    let body = state(|s| {
        rules::encode(&rules::Event {
            target,
            id: rules::next_id(&mut s.ids),
            sent_at: wall(),
            dimension: dimension.to_owned(),
        })
    });
    if let Ok(body) = body {
        relay_dispatch::feature_send(&code, &body);
    }
}

fn clear() {
    state(|s| {
        s.names.clear();
        s.own = None;
    });
    if state(|s| std::mem::take(&mut s.published)) {
        pat::publish(&[]);
    }
    pat::publish_hand(None);
}

pub fn tick(host: &mut dyn ClientHost) {
    let clicked = host
        .mod_key_mapping(ID, "pat")
        .ok()
        .and_then(|key| key.consume_click(host).ok())
        .unwrap_or(false);
    let session = if host.on(ID) {
        crate::public_chat::session_scope(&*host)
    } else {
        None
    };
    let player = host.local_player();
    let dimension = player.and_then(|p| p.dimension(&*host)).map(|d| d.to_string());
    let scope = session
        .as_ref()
        .zip(dimension.as_ref())
        .map(|(s, d)| format!("{s}|{d}"));
    let current = scope.clone().unwrap_or_default();
    state(|s| {
        if s.scope != current {
            s.scope = current;
            s.generation = s.generation.wrapping_add(1);
            s.patter.stop();
            s.receiver.reset();
            s.inbox.clear();
        }
    });
    let (Some(_), Some(player), Some(dimension)) = (scope, player, dimension) else {
        clear();
        return;
    };
    let own = player.uuid();
    let tab = tab(&*host);
    let c = conditions(&*host, true);
    if !c.alive || c.spectator {
        state(|s| s.patter.stop());
    }
    if clicked && rules::key_pressed(true, &c) {
        press(host, own, &dimension, &tab);
    }
    let inbound = state(|s| s.inbox.drain(s.generation));
    if !inbound.is_empty() {
        let policy = rules::Policy::parse(setting(&*host, "pat_policy").as_deref());
        let notify = setting(&*host, "pat_notify").as_deref() != Some("false");
        let own_position = player.entity().position(&*host);
        for e in inbound {
            let sender_position = pat::seen(&e.name)
                .and_then(|id| host.entity(id))
                .and_then(|entity| entity.position(&*host));
            let accepted = state(|s| {
                let ctx = rules::Context {
                    own,
                    policy,
                    now: now(s),
                    wall: wall(),
                    dimension: &dimension,
                    own_position,
                    sender_position,
                };
                s.receiver.accept(&ctx, &e)
            });
            if accepted.is_ok() && notify {
                let text = rules::notice(language(&*host), &e.name);
                let _ = host.set_overlay_message(Text::literal(&text), false);
            }
        }
    }
    let left = player.entity().main_arm(&*host) == Some(MainHand::Left);
    state(|s| {
        s.names = tab;
        s.own = Some((own, left));
    });
}

/// `render_frame_pre`: the arms and hand to draw this frame, after `render_frame_post` cleared them.
pub fn frame() {
    let Some((local, remote, names, own)) = state(|s| {
        let own = s.own?;
        let t = now(s);
        Some((s.patter.pose(t), s.receiver.active(t), s.names.clone(), own))
    }) else {
        return;
    };
    pat::publish_hand(local.map(|gesture| (own.0, own.1, gesture)));
    let mut arms = Vec::with_capacity(remote.len() + 1);
    if let Some(p) = local {
        arms.push(arm(Model { entity: 0, join: 0 }, p));
    }
    for (uuid, p) in remote {
        if let Some(entity) = names
            .iter()
            .find(|(id, _)| *id == uuid)
            .and_then(|(_, name)| pat::seen(name))
        {
            arms.push(arm(Model { entity, join: 1 }, p));
        }
    }
    let publish = state(|s| {
        let was = s.published;
        s.published = !arms.is_empty();
        was || s.published
    });
    if publish {
        pat::publish(&arms);
    }
}

fn arm(model: Model, p: rules::Pose) -> Arm {
    let a = rules::arm_pose(p);
    Arm {
        model,
        left: None,
        weight: a.weight,
        rotation: a.rotation,
    }
}
