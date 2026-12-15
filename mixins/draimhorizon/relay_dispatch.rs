// Relay lifecycle shared by the native adapter and the public Sunrise callbacks: connecting,
// relay events, friend-consent frames and the paced send round. A host supplies the session, the
// transport and the frames of the mod's other features; the process-local state stays in
// client_state, so both callback paths drive one owner.
use crate::claims;
use crate::client_host::{RemoteSession, SessionHost};
use crate::client_state::{Client, NetStatus, Relay, party_path, state};
use crate::party;
use crate::relay_settings;
use crate::waypoints;
use claim_borders_relay_client::relay_types::{self as websocket, Peer, Transport};
use claim_borders_relay_client::translation::Language;

macro_rules! tr {
    ($language:expr, $russian:literal, $english:literal $(, $arg:expr)* $(,)?) => {
        match $language {
            Language::Russian => format!($russian $(, $arg)*),
            Language::English => format!($english $(, $arg)*),
        }
    };
}

/// Where and as whom the transport connects; the host computes the realm from `address`.
pub struct TransportConfig {
    pub url: String,
    pub address: String,
    pub uuid: u128,
    pub name: String,
    pub identity_path: std::path::PathBuf,
    pub access_token: Option<String>,
}

/// What each callback path provides beyond the session reads.
pub trait RelayHost: SessionHost {
    /// The interface language for notices.
    fn language(&self) -> Language;
    /// Start the background transport. Dropping the box cancels it.
    fn spawn_transport(&mut self, config: TransportConfig) -> Result<Box<dyn Transport>, String>;
    /// Frames of the mod's other features (claim observations and memory, schematic previews,
    /// found POIs, pats). `single`: the peer's only session; `friend`: also its pinned identity.
    /// True when the frame belonged to such a feature, handled or not; party frames return false.
    fn deliver_feature(
        &mut self,
        peer: &Peer,
        body: &str,
        tab: &[(u128, String)],
        single: bool,
        friend: bool,
    ) -> bool;
    /// A new relay connection: features drop what they kept from the previous one.
    fn network_connected(&mut self);
    /// `/party sync`: ask the server for the player's claims again where it lists them.
    fn claims_sync(&mut self);
    /// The relay connection changed, so translators that use it start over.
    fn translators_changed(&mut self);
    /// The local player's state friends see, when the player exists.
    fn party_snapshot(&mut self) -> Option<party::Snapshot>;
}

pub fn now(c: &Client) -> u64 {
    c.started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

pub fn session_matches(remote: &RemoteSession) -> bool {
    state(|c| c.scope == remote.scope() && c.own == remote.uuid)
}

/// The server's player list (UUID, name), cached for a second.
pub fn cached_online(host: &mut impl SessionHost) -> Vec<(u128, String)> {
    if let Some(tab) = state(|c| {
        (!c.tab_cache.is_empty() && now(c).saturating_sub(c.tab_at) < 1000)
            .then(|| c.tab_cache.clone())
    }) {
        return tab;
    }
    let tab = host.session_players();
    state(|c| {
        c.tab_at = now(c);
        c.tab_cache = tab.clone();
    });
    tab
}

/// The local player's relay identity code for the current connection, or empty.
pub fn own_identity() -> String {
    state(|c| c.own_code.clone())
}

/// Peers of the current connection that are the single session of a player listed on this
/// server under that name, as the claim directory announces to.
pub fn feature_peers(host: &mut impl SessionHost) -> Vec<Peer> {
    let tab = cached_online(host);
    state(|c| {
        if !c.connected {
            Vec::new()
        } else {
            c.peers
                .iter()
                .filter(|p| {
                    p.uuid != c.own
                        && c.peers.iter().filter(|q| q.uuid == p.uuid).count() == 1
                        && tab
                            .iter()
                            .any(|(id, name)| *id == p.uuid && name.eq_ignore_ascii_case(&p.name))
                })
                .cloned()
                .collect()
        }
    })
}

/// True when `code` is the only connected session of `uuid` and that session is listed
/// under `name`. A stale code or a duplicate session for the same player never matches.
pub fn is_single_peer(code: &str, uuid: u128, name: &str) -> bool {
    state(|c| {
        c.connected
            && c.peers.iter().filter(|p| p.uuid == uuid).count() == 1
            && c.peers
                .iter()
                .any(|p| p.code == code && p.uuid == uuid && p.name.eq_ignore_ascii_case(name))
    })
}

/// Sends one feature frame to a peer code through the current transport. False without one.
pub fn feature_send(code: &str, body: &str) -> bool {
    state(|c| {
        c.network
            .as_ref()
            .is_some_and(|h| h.send(code, body).is_ok())
    })
}

pub fn stop_network(c: &mut Client) {
    c.network = None;
    c.relay = Relay::Off;
    c.connected = false;
    c.network_status = NetStatus::Off;
    c.peers.clear();
    c.pending_codes.clear();
    c.controls.clear();
    c.pages.clear();
    c.cached_territories.clear();
    c.last_claims.clear();
    c.last_status.clear();
    c.last_snapshots.clear();
    c.last_hello.clear();
    if let Some(p) = &mut c.party {
        p.disconnect();
    }
}

/// The mod was switched off: drop the transport and every transient queue.
pub fn disable() {
    state(|c| {
        c.relay = Relay::Off;
        stop_network(c);
    });
}

pub fn start_network(host: &mut impl RelayHost) -> Result<(), String> {
    let language = host.language();
    let tab = cached_online(host);
    let remote = host.remote_session().ok_or(tr!(
        language,
        "Relay работает после входа на игровой сервер.",
        "The relay works after joining a game server."
    ))?;
    let uuid = remote.uuid;
    let scope = remote.scope();
    let changed = || {
        tr!(
            language,
            "Подключение изменилось. Повторите действие.",
            "The session changed. Try again."
        )
    };
    if !session_matches(&remote) {
        return Err(changed());
    }
    let name = tab
        .iter()
        .find(|(id, _)| *id == uuid)
        .map(|(_, n)| n.clone())
        .unwrap_or(remote.name);
    let ready = state(|c| {
        if c.network.is_some() {
            return Err(tr!(
                language,
                "Relay уже подключается или подключён. Для смены адреса отключите его.",
                "The relay is already connecting or connected. Disconnect it to change the address."
            ));
        }
        if c.pins.is_none() || c.party.is_none() {
            return Err(tr!(
                language,
                "Хранилище пати или проверенных ключей недоступно.",
                "Friends or trusted key storage is unavailable."
            ));
        }
        Ok((
            c.root.join(format!("relay-identity-{uuid:032x}.json")),
            c.started,
        ))
    })?;
    let settings = relay_settings::Settings::managed();
    // Spawned outside the lock: the host may touch the network stack.
    let handle = host.spawn_transport(TransportConfig {
        url: settings.url.clone(),
        address: remote.address,
        uuid,
        name,
        identity_path: ready.0,
        access_token: settings.access_token.clone(),
    })?;
    if !host
        .remote_session()
        .is_some_and(|remote| remote.scope() == scope && remote.uuid == uuid)
    {
        return Err(changed());
    }
    state(|c| {
        if c.scope != scope || c.own != uuid || c.started != ready.1 || c.network.is_some() {
            return Err(changed());
        }
        c.manual_off = false;
        c.network = Some(handle);
        c.relay = Relay::WebSocket;
        c.connected = false;
        c.network_status = NetStatus::Connecting;
        Ok(())
    })
}

/// Connect on its own when the player wants that, at most every three seconds.
pub fn auto_connect(host: &mut impl RelayHost) {
    if host.remote_session().is_none() {
        return;
    }
    let auto = state(|c| {
        c.auto_relay
            && !c.manual_off
            && c.network.is_none()
            && (c.last_auto == 0 || now(c).saturating_sub(c.last_auto) >= 3000)
    });
    if auto {
        state(|c| c.last_auto = now(c).max(1));
        if let Err(error) = start_network(host) {
            state(|c| c.network_status = NetStatus::Text(error));
        }
    }
}

/// Relay peers in the player list under their name and with a pinned or pending identity.
pub fn active_peers(host: &mut impl SessionHost) -> Vec<(u128, String)> {
    let tab = cached_online(host);
    state(|c| {
        if !c.connected {
            return Vec::new();
        }
        c.peers
            .iter()
            .filter(|peer| {
                tab.iter()
                    .any(|(uuid, name)| *uuid == peer.uuid && name.eq_ignore_ascii_case(&peer.name))
                    && (c
                        .pins
                        .as_ref()
                        .and_then(|pins| pins.get(&c.scope, peer.uuid))
                        == Some(peer.code.as_str())
                        || c.pending_codes.get(&peer.uuid) == Some(&peer.code))
            })
            .map(|p| (p.uuid, p.name.clone()))
            .collect()
    })
}

fn frame_kind(body: &str) -> Option<String> {
    let value =
        serde_json::from_str::<serde_json::Value>(body.strip_prefix(party::PREFIX)?).ok()?;
    value.as_array()?.first()?.as_str().map(str::to_owned)
}

/// One relay message: another feature's frame, or a friend-consent frame of the party. Returns
/// a notice for the player.
pub fn receive(
    host: &mut impl RelayHost,
    peer: Peer,
    body: String,
    tab: &[(u128, String)],
) -> Option<String> {
    if !tab
        .iter()
        .any(|(uuid, name)| *uuid == peer.uuid && name.eq_ignore_ascii_case(&peer.name))
    {
        return None;
    }
    let (single, friend) = state(|c| {
        let single = c.peers.iter().filter(|p| p.uuid == peer.uuid).count() == 1;
        let pinned =
            c.pins.as_ref().and_then(|p| p.get(&c.scope, peer.uuid)) == Some(peer.code.as_str());
        (single, single && pinned)
    });
    if host.deliver_feature(&peer, &body, tab, single, friend) {
        return None;
    }
    let kind = frame_kind(&body)?;
    let language = host.language();
    let text =
        |russian: &str, english: &str| language.text(russian, english).replace("{}", &peer.name);
    state(|c| {
        let time = now(c);
        if !c.connected || peer.uuid == c.own {
            return None;
        }
        let mut candidate = c.party.as_ref()?.clone();
        let pinned = c.pins.as_ref()?.get(&c.scope, peer.uuid);
        let pending = candidate.awaiting(peer.uuid, time);
        let allowed = relay_settings::permits_frame(
            pinned,
            c.pending_codes.get(&peer.uuid).map(String::as_str),
            pending,
            &kind,
            &peer.code,
        );
        if !allowed {
            return None;
        }
        let pinned_key = pinned == Some(peer.code.as_str());
        let before = candidate.friends();
        let pending_before = candidate.pending(time);
        let mut frames = candidate.receive(peer.uuid, &peer.name, &body, time).ok()?;
        // A friend that forgot us re-invites from the key we pinned: that key is
        // already trusted, so relink without another manual confirmation.
        let relinked = kind == "i"
            && pinned_key
            && before.iter().any(|f| f.uuid == peer.uuid)
            && candidate.pending(time).iter().any(|f| f.uuid == peer.uuid);
        if relinked {
            frames.extend(candidate.accept(peer.uuid, time).ok()?);
        }
        if c.controls.len() + frames.len() > 32 {
            return None;
        }
        let after = candidate.friends();
        let changed = before != after;
        let invited = !pending_before.iter().any(|f| f.uuid == peer.uuid)
            && candidate.pending(time).iter().any(|f| f.uuid == peer.uuid);
        if changed {
            let mut pins = c.pins.as_ref()?.clone();
            let saved = if after.iter().any(|f| f.uuid == peer.uuid) {
                pins.pin(&c.scope, peer.uuid, &peer.code)
            } else {
                pins.remove(&c.scope, peer.uuid);
                Ok(())
            };
            if let Err(error) = saved
                .and_then(|_| pins.save(&c.root.join("relay-contacts.json")))
                .and_then(|_| candidate.save(&party_path(c)))
            {
                return Some(error);
            }
            c.pins = Some(pins);
        } else if relinked || kind == "a" {
            // The friend list is unchanged but its bond was replaced.
            if let Err(error) = candidate.save(&party_path(c)) {
                return Some(error);
            }
        }
        c.party = Some(candidate);
        if kind == "i" {
            c.pending_codes.insert(peer.uuid, peer.code.clone());
        }
        if changed || matches!(kind.as_str(), "h" | "r" | "a") {
            c.last_claims.remove(&peer.uuid);
            c.last_status.remove(&peer.uuid);
            c.pages.retain(|f| f.uuid != peer.uuid);
            c.cached_territories.clear();
        }
        c.controls.extend(frames);
        if kind == "n" {
            Some(text(
                "{} отклонил приглашение",
                "{} declined the invitation",
            ))
        } else if relinked {
            Some(text(
                "Дружба с {} восстановлена автоматически",
                "Friendship with {} was relinked automatically",
            ))
        } else if invited {
            Some(text(
                "Приглашение от {}. Откройте J → Заявки.",
                "Invitation from {}. Open J → Requests.",
            ))
        } else if changed {
            Some(text(
                "Список друзей обновлён: {}",
                "Friends list updated: {}",
            ))
        } else {
            None
        }
    })
}

/// Take up to 64 relay events and apply them.
pub fn poll(host: &mut impl RelayHost) {
    let events = state(|c| {
        let mut events = Vec::new();
        if let Some(handle) = &c.network {
            for _ in 0..64 {
                if let Some(event) = handle.try_event() {
                    events.push(event);
                } else {
                    break;
                }
            }
        }
        events
    });
    if events.is_empty() {
        return;
    }
    let tab = cached_online(host);
    for event in events {
        match event {
            websocket::Event::Connected { code } => {
                host.network_connected();
                state(|c| {
                    c.connected = true;
                    c.own_code = code;
                    c.network_status = NetStatus::Connected;
                    c.controls.clear();
                    c.pages.clear();
                    c.last_hello.clear();
                    c.last_status.clear();
                    c.last_snapshots.clear();
                    c.last_claims.clear();
                    if let Some(p) = &mut c.party {
                        p.disconnect();
                    }
                });
            }
            websocket::Event::Peers(peers) => state(|c| {
                if let Some(p) = &mut c.party {
                    for friend in p.friends() {
                        let present = c
                            .pins
                            .as_ref()
                            .and_then(|pins| pins.get(&c.scope, friend.uuid))
                            .is_some_and(|code| {
                                peers
                                    .iter()
                                    .any(|peer| peer.uuid == friend.uuid && peer.code == code)
                            });
                        if !present {
                            p.forget_session(friend.uuid);
                            c.last_hello.remove(&friend.uuid);
                            c.last_status.remove(&friend.uuid);
                            c.last_claims.remove(&friend.uuid);
                        }
                    }
                }
                c.peers = peers;
                c.cached_territories.clear();
            }),
            websocket::Event::Message { peer, body } => {
                if let Some(notice) = receive(host, peer, body, &tab) {
                    state(|c| c.menu_feedback = notice.clone());
                    host.session_notice(&format!("[Party] {notice}"));
                }
            }
            websocket::Event::Disconnected { reason } => state(|c| {
                c.connected = false;
                c.network_status = NetStatus::Lost(reason);
                c.peers.clear();
                c.controls.clear();
                c.pages.clear();
                c.pending_codes.clear();
                c.last_claims.clear();
                c.last_status.clear();
                c.last_snapshots.clear();
                c.last_hello.clear();
                c.cached_territories.clear();
                if let Some(p) = &mut c.party {
                    p.disconnect();
                }
            }),
            websocket::Event::Notice { message } => {
                state(|c| c.network_status = NetStatus::Text(message))
            }
        }
    }
}

/// Once a game tick while connected: session hellos, claim pages, then the player's status, at
/// most 16 frames and never faster than every 50 ms.
pub fn send_round(host: &mut impl RelayHost) {
    if !state(|c| {
        c.relay == Relay::WebSocket && c.connected && now(c).saturating_sub(c.last_send) >= 50
    }) {
        return;
    }
    let tab = active_peers(host);
    let Some(snapshot) = host.party_snapshot() else {
        return;
    };
    let own_claims = claims::with_state(|s| s.shared_claims());
    let warn = state(|c| {
        let exceeds = own_claims.as_ref().is_some_and(|claims| claims.len() > 64);
        if exceeds && !c.share_warning {
            c.share_warning = true;
            true
        } else {
            false
        }
    });
    if warn {
        host.session_notice("[Party] Sharing supports at most 64 claims. Your full private list is retained locally; friend territory sharing is cleared for this update.");
    }
    for _ in 0..16 {
        let outgoing = state(|c| {
            let time = now(c);
            c.last_send = time;
            if c.own_claims != own_claims {
                c.own_claims = own_claims.clone();
                if c.own_claims
                    .as_ref()
                    .is_none_or(|claims| claims.len() <= 64)
                {
                    c.share_warning = false;
                }
                c.claim_revision = c.claim_revision.saturating_add(1);
                c.pages.clear();
                c.last_claims.clear();
            }
            let p = c.party.as_mut()?;
            let mut friends: Vec<_> = p.friends().iter().map(|f| f.uuid).collect();
            let count = friends.len();
            if count > 0 {
                friends.rotate_left(c.status_cursor % count);
            }
            for uuid in friends
                .iter()
                .copied()
                .filter(|id| tab.iter().any(|(u, _)| u == id))
            {
                if !p.peer_ready(uuid)
                    && (!c.last_hello.contains_key(&uuid)
                        || time.saturating_sub(*c.last_hello.get(&uuid).unwrap_or(&0)) >= 10_000)
                {
                    if let Ok(frames) = p.start_session(uuid, time)
                        && c.controls.len() + frames.len() <= 32
                    {
                        c.controls.extend(frames);
                    }
                    c.last_hello.insert(uuid, time);
                }
                if p.peer_ready(uuid) && c.last_claims.get(&uuid) != Some(&c.claim_revision) {
                    let shared: Vec<_> = c
                        .own_claims
                        .as_deref()
                        .unwrap_or(&[])
                        .iter()
                        .map(|claim| party::Claim {
                            dimension: claim.dimension.clone(),
                            x: claim.x,
                            z: claim.z,
                        })
                        .collect();
                    // Never present a truncated set as the friend's complete territory.
                    // More than 64 claims shares an empty set, with one local warning.
                    let bounded = if shared.len() > 64 {
                        &[][..]
                    } else {
                        shared.as_slice()
                    };
                    if let Ok(frames) = p.claims_for(uuid, c.claim_revision, bounded)
                        && c.pages.len() + frames.len() <= 256
                    {
                        c.pages.extend(frames);
                        c.last_claims.insert(uuid, c.claim_revision);
                    }
                }
            }
            // Keep an offline removal queued until the player returns during this connection.
            let waiting = c.controls.len();
            for _ in 0..waiting {
                let Some(frame) = c.controls.pop_front() else {
                    break;
                };
                if tab.iter().any(|(id, _)| *id == frame.uuid) {
                    return Some(frame);
                }
                if frame.body.starts_with("[DHP1] [\"d\",") {
                    c.controls.push_back(frame);
                }
            }
            for uuid in friends
                .iter()
                .copied()
                .filter(|id| tab.iter().any(|(u, _)| u == id))
            {
                if p.peer_ready(uuid)
                    && (!c.last_status.contains_key(&uuid)
                        || (time.saturating_sub(*c.last_status.get(&uuid).unwrap_or(&0)) >= 50
                            && (c.last_snapshots.get(&uuid) != Some(&snapshot)
                                || time.saturating_sub(*c.last_status.get(&uuid).unwrap_or(&0))
                                    >= 1000)))
                    && let Ok(frame) = p.snapshot_for(uuid, snapshot.clone())
                {
                    c.last_status.insert(uuid, time);
                    c.last_snapshots.insert(uuid, snapshot.clone());
                    c.status_cursor = c.status_cursor.wrapping_add(1);
                    return Some(frame);
                }
            }
            while let Some(frame) = c.pages.pop_front() {
                if tab.iter().any(|(id, _)| *id == frame.uuid) && p.peer_ready(frame.uuid) {
                    return Some(frame);
                }
            }
            None
        });
        let Some(frame) = outgoing else {
            return;
        };
        state(|c| {
            let code = c
                .pins
                .as_ref()
                .and_then(|p| p.get(&c.scope, frame.uuid))
                .map(str::to_owned)
                .or_else(|| c.pending_codes.get(&frame.uuid).cloned());
            let result = match (&c.network, code) {
                (Some(handle), Some(code)) => handle.send(&code, &frame.body),
                _ => Err("Relay contact unavailable.".into()),
            };
            if let Err(error) = result {
                // A full worker queue must not discard a claims page or consent response.
                if frame.body.starts_with("[DHP1] [\"c\",") {
                    c.pages.push_front(frame);
                } else if frame.body.starts_with("[DHP1] [\"s\",") {
                    c.last_status.remove(&frame.uuid);
                } else if c.controls.len() < 32 {
                    c.controls.push_front(frame);
                }
                c.network_status = NetStatus::Text(error);
            }
        });
    }
}

/// `/wp`: the player's saved markers on this server.
pub fn waypoint_command(host: &mut impl RelayHost, args: &[&str]) -> Result<Vec<String>, String> {
    let player = host.party_snapshot().ok_or("Join a world first.")?;
    state(|c| {
        let store = c
            .waypoints
            .as_ref()
            .ok_or("Waypoint storage unavailable; check the startup error.")?;
        // Mutate a candidate and save before replacing live state (failed writes retain the old data).
        let mut next = store.clone();
        let action = args.first().copied().unwrap_or("help");
        let mut lines = Vec::new();
        match action {
            "add" => {
                let mut start = 1;
                let mut color = 0xffcc55;
                if args.get(start).is_some_and(|s| s.starts_with('#')) {
                    color = waypoints::parse_color(args[start]).map_err(|e| e.to_string())?;
                    start += 1;
                }
                let name = args.get(start..).unwrap_or(&[]).join(" ");
                let id = next
                    .add(&c.scope, &player.dimension, &name, player.position, color)
                    .map_err(|e| e.to_string())?;
                lines.push(format!("[Waypoints] Added #{id}: {name}"));
            }
            "set" if args.len() >= 6 => {
                let parse = |s: &str| {
                    s.parse::<f64>()
                        .map_err(|_| "Invalid coordinate.".to_owned())
                };
                let pos = [parse(args[1])?, parse(args[2])?, parse(args[3])?];
                let color = waypoints::parse_color(args[4]).map_err(|e| e.to_string())?;
                let name = args[5..].join(" ");
                let id = next
                    .add(&c.scope, &player.dimension, &name, pos, color)
                    .map_err(|e| e.to_string())?;
                lines.push(format!("[Waypoints] Added #{id}: {name}"));
            }
            "rename" if args.len() >= 3 => {
                let id = args[1].parse().map_err(|_| "Invalid waypoint id.")?;
                next.rename(&c.scope, id, &args[2..].join(" "))
                    .map_err(|e| e.to_string())?;
                lines.push(format!("[Waypoints] Renamed #{id}."));
            }
            "color" if args.len() == 3 => {
                let id = args[1].parse().map_err(|_| "Invalid waypoint id.")?;
                next.recolor(
                    &c.scope,
                    id,
                    waypoints::parse_color(args[2]).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
                lines.push(format!("[Waypoints] Recolored #{id}."));
            }
            "remove" | "delete" if args.len() == 2 => {
                let id = args[1].parse().map_err(|_| "Invalid waypoint id.")?;
                next.remove(&c.scope, id).map_err(|e| e.to_string())?;
                lines.push(format!("[Waypoints] Removed #{id}."));
            }
            "list" if args.len() == 1 => {
                lines.push("[Waypoints] Saved markers on this server:".into());
                lines.extend(
                    store.all(&c.scope).iter().map(|w| {
                        format!("#{} {} [{}] #{:06X}", w.id, w.name, w.dimension, w.color)
                    }),
                );
                return Ok(lines);
            }
            _ => {
                return Ok(vec![
                    "[Waypoints] /wp add [#RRGGBB] name | set x y z #RRGGBB name".into(),
                    "[Waypoints] /wp rename id name | color id #RRGGBB | remove id | list".into(),
                ]);
            }
        }
        next.save(&c.root.join("waypoints.json"))
            .map_err(|e| e.to_string())?;
        c.waypoints = Some(next);
        Ok(lines)
    })
}

/// `/party` and `/friend`: relay connection, invitations and the friend list.
pub fn party_command(host: &mut impl RelayHost, args: &[&str]) -> Result<Vec<String>, String> {
    let language = host.language();
    if host.remote_session().is_none() {
        return Err("Party requires a multiplayer server.".into());
    }
    let action = args.first().copied().unwrap_or("help");
    if action == "relay" && args.len() == 2 {
        return match args[1] {
            "on" | "connect" => {
                let retry = state(|c| {
                    let time = now(c);
                    if c.last_auto != 0 && time.saturating_sub(c.last_auto) < 3000 {
                        return false;
                    }
                    stop_network(c);
                    c.last_auto = time.max(1);
                    true
                });
                if !retry {
                    return Err(tr!(
                        language,
                        "Повторите подключение через несколько секунд.",
                        "Retry the connection in a few seconds."
                    ));
                }
                start_network(host)?;
                host.translators_changed();
                Ok(vec![tr!(
                    language,
                    "[Party] Подключение к WebSocket relay.",
                    "[Party] Connecting to WebSocket relay."
                )])
            }
            "off" => {
                state(|c| {
                    stop_network(c);
                    c.manual_off = true;
                });
                host.translators_changed();
                Ok(vec![tr!(
                    language,
                    "[Party] Relay отключён.",
                    "[Party] Relay disconnected."
                )])
            }
            _ => Err(tr!(
                language,
                "/party relay on|off. Состояние подключения: J → Настройки → Сеть.",
                "/party relay on|off. Connection status: J → Settings → Network."
            )),
        };
    }
    if action == "sync" && args.len() == 1 {
        host.claims_sync();
        state(|c| {
            c.last_claims.clear();
            c.pages.clear();
        });
        return Ok(vec![tr!(
            language,
            "[Party] Обновляются ваши приваты с сервера; обмен с друзьями идёт только через relay.",
            "[Party] Refreshing your claims from the server; sharing with friends goes through the relay only."
        )]);
    }
    let tab = cached_online(host);
    state(|c| {
        let time = now(c);
        let p = c.party.as_mut().ok_or("Party storage unavailable.")?;
        if action == "list" && args.len() == 1 {
            let mut lines = vec![tr!(
                language,
                "[Party] {}. Ваш код: {}",
                "[Party] {}. Your code: {}",
                c.network_status.text(language),
                c.own_code
            )];
            lines.extend(p.friends().iter().map(|f| format!("[Party] {}", f.name)));
            lines.extend(p.pending(time).iter().map(|f| {
                let name = &f.name;
                tr!(
                    language,
                    "[Party] Приглашение {name}. Откройте J → Заявки.",
                    "[Party] Invitation {name}. Open J → Requests."
                )
            }));
            return Ok(lines);
        }
        if matches!(
            action,
            "invite" | "add" | "accept" | "decline" | "remove" | "delete"
        ) && args.len() == 2
        {
            if c.controls.len() >= 32 {
                return Err(tr!(
                    language,
                    "Очередь занята. Повторите действие чуть позже.",
                    "The queue is full. Try again shortly."
                ));
            }
            let removing = matches!(action, "remove" | "delete");
            let (uuid, name, code) = if removing {
                let matches: Vec<_> = p
                    .friends()
                    .into_iter()
                    .filter(|f| {
                        f.name.eq_ignore_ascii_case(args[1])
                            || format!("{:032x}", f.uuid) == args[1]
                    })
                    .collect();
                if matches.len() != 1 {
                    return Err(tr!(
                        language,
                        "Выберите одного друга.",
                        "Select exactly one friend."
                    ));
                }
                let f = &matches[0];
                let code = c
                    .pins
                    .as_ref()
                    .and_then(|s| s.get(&c.scope, f.uuid))
                    .unwrap_or("")
                    .to_owned();
                (f.uuid, f.name.clone(), code)
            } else {
                if !c.connected {
                    return Err(tr!(
                        language,
                        "Сначала подключитесь к relay в меню.",
                        "Connect to the relay in the menu first."
                    ));
                }
                let code = args[1].trim().to_ascii_lowercase();
                let matches: Vec<_> = c
                    .peers
                    .iter()
                    .filter(|peer| peer.code == code || peer.name.eq_ignore_ascii_case(&code))
                    .collect();
                if matches.len() != 1 {
                    return Err(tr!(
                        language,
                        "Выбери одного доступного игрока из списка пользователей мода.",
                        "Pick exactly one available player from the mod users list."
                    ));
                }
                let peer = matches[0];
                if c.peers.iter().filter(|p| p.uuid == peer.uuid).count() != 1 {
                    return Err(tr!(
                        language,
                        "Для игрока обнаружено несколько ключей. Дождитесь переподключения.",
                        "Several keys were found for this player. Wait for them to reconnect."
                    ));
                }
                let code = peer.code.clone();
                if !tab
                    .iter()
                    .any(|(id, name)| *id == peer.uuid && name.eq_ignore_ascii_case(&peer.name))
                {
                    return Err(tr!(
                        language,
                        "Друг не найден в онлайн-списке игрового сервера.",
                        "Friend not found in the game server's online list."
                    ));
                }
                (peer.uuid, peer.name.clone(), code)
            };
            if uuid == c.own {
                return Err(tr!(
                    language,
                    "Нельзя пригласить себя.",
                    "You cannot invite yourself."
                ));
            }
            let mut candidate = p.clone();
            let mut pins = c
                .pins
                .as_ref()
                .ok_or(tr!(
                    language,
                    "Хранилище доверенных ключей недоступно.",
                    "Trusted key storage is unavailable."
                ))?
                .clone();
            let frames = match action {
                "invite" | "add" => {
                    if pins.get(&c.scope, uuid).is_some_and(|old| old != code) {
                        return Err(tr!(
                            language,
                            "Ключ игрока изменился. Удалите прежнюю дружбу и подтвердите новое приглашение.",
                            "The player's key changed. Remove the old friendship and confirm the new invitation."
                        ));
                    }
                    candidate.invite(uuid, &name, time)?
                }
                "accept" | "decline" => {
                    if c.pending_codes.get(&uuid) != Some(&code) {
                        return Err(tr!(
                            language,
                            "Приглашение не соответствует выбранному игроку.",
                            "The invitation does not match the selected player."
                        ));
                    }
                    if action == "decline" {
                        candidate.decline(uuid, time)?
                    } else {
                        let frames = candidate.accept(uuid, time)?;
                        pins.pin(&c.scope, uuid, &code)?;
                        frames
                    }
                }
                _ => {
                    let frames = candidate.remove(uuid)?;
                    pins.remove(&c.scope, uuid);
                    frames
                }
            };
            pins.save(&c.root.join("relay-contacts.json"))?;
            candidate.save(&party_path(c))?;
            c.pins = Some(pins);
            c.party = Some(candidate);
            c.pages.retain(|f| f.uuid != uuid);
            c.controls.retain(|f| f.uuid != uuid);
            c.last_claims.remove(&uuid);
            c.last_status.remove(&uuid);
            c.cached_territories.clear();
            // Retain the exact selected destination until its queued ACK/removal has been delivered.
            if !code.is_empty() {
                c.pending_codes.insert(uuid, code);
            }
            c.controls.extend(frames);
            return Ok(vec![format!("[Party] {action}: {name}")]);
        }
        Ok(vec![tr!(
            language,
            "[Party] /party relay on|off | invite НИК | accept НИК | decline НИК | remove НИК | list | sync",
            "[Party] /party relay on|off | invite NAME | accept NAME | decline NAME | remove NAME | list | sync"
        )])
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client_host::RemoteSession;
    use std::{collections::VecDeque, sync::Mutex as StdMutex};

    struct Fake {
        tab: Vec<(u128, String)>,
        notices: Vec<String>,
        features: Vec<String>,
        reset_during_spawn: bool,
    }

    impl SessionHost for Fake {
        fn remote_session(&self) -> Option<RemoteSession> {
            Some(RemoteSession {
                address: "play.example".into(),
                uuid: 1,
                name: "Me".into(),
            })
        }
        fn session_players(&mut self) -> Vec<(u128, String)> {
            self.tab.clone()
        }
        fn session_notice(&mut self, text: &str) {
            self.notices.push(text.into());
        }
    }

    impl RelayHost for Fake {
        fn language(&self) -> Language {
            Language::English
        }
        fn spawn_transport(&mut self, _: TransportConfig) -> Result<Box<dyn Transport>, String> {
            if self.reset_during_spawn {
                crate::client_state::reset();
                return Ok(Box::new(Events(StdMutex::new(VecDeque::new()))));
            }
            Err("no network in tests".into())
        }
        fn deliver_feature(
            &mut self,
            _: &Peer,
            body: &str,
            _: &[(u128, String)],
            single: bool,
            friend: bool,
        ) -> bool {
            if body.starts_with("[DHO1] ") {
                self.features
                    .push(format!("{body} single={single} friend={friend}"));
                return true;
            }
            false
        }
        fn network_connected(&mut self) {}
        fn claims_sync(&mut self) {}
        fn translators_changed(&mut self) {}
        fn party_snapshot(&mut self) -> Option<party::Snapshot> {
            None
        }
    }

    struct Events(StdMutex<VecDeque<websocket::Event>>);
    impl Transport for Events {
        fn try_event(&self) -> Option<websocket::Event> {
            self.0.lock().unwrap().pop_front()
        }
        fn send(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn peer(uuid: u128, name: &str) -> Peer {
        Peer {
            code: format!("code{uuid}"),
            uuid,
            name: name.into(),
        }
    }

    #[test]
    fn relay_events_reach_the_feature_sink_only_for_listed_players_and_disconnect_clears_state() {
        let _serial = crate::client_state::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::client_state::reset();
        let mut host = Fake {
            tab: vec![(2, "Alex".into())],
            notices: Vec::new(),
            features: Vec::new(),
            reset_during_spawn: false,
        };
        let events = VecDeque::from([
            websocket::Event::Connected {
                code: "mine".into(),
            },
            websocket::Event::Peers(vec![peer(2, "Alex"), peer(3, "Ghost")]),
            websocket::Event::Message {
                peer: peer(2, "Alex"),
                body: "[DHO1] hello".into(),
            },
            // Not in the server's player list under that name: never delivered.
            websocket::Event::Message {
                peer: peer(3, "Ghost"),
                body: "[DHO1] spoof".into(),
            },
        ]);
        state(|c| c.network = Some(Box::new(Events(StdMutex::new(events)))));
        poll(&mut host);
        assert_eq!(host.features, ["[DHO1] hello single=true friend=false"]);
        assert!(state(|c| c.connected
            && c.own_code == "mine"
            && c.peers.len() == 2));
        let lost = VecDeque::from([websocket::Event::Disconnected {
            reason: "gone".into(),
        }]);
        state(|c| c.network = Some(Box::new(Events(StdMutex::new(lost)))));
        poll(&mut host);
        assert!(state(|c| !c.connected
            && c.peers.is_empty()
            && c.controls.is_empty()));
        crate::client_state::reset();
    }

    #[test]
    fn party_commands_need_a_connection_before_inviting() {
        let _serial = crate::client_state::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::client_state::reset();
        let mut host = Fake {
            tab: Vec::new(),
            notices: Vec::new(),
            features: Vec::new(),
            reset_during_spawn: false,
        };
        // Without storage the party is unavailable rather than silently ignored.
        assert!(party_command(&mut host, &["invite", "Alex"]).is_err());
        let help = party_command(&mut host, &["relay", "bogus"]).unwrap_err();
        assert!(help.contains("/party relay on|off"));
    }

    #[test]
    fn a_stale_scope_cannot_start_transport_and_a_reset_during_spawn_cannot_restore_it() {
        let _serial = crate::client_state::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::client_state::reset();
        let mut host = Fake {
            tab: Vec::new(),
            notices: Vec::new(),
            features: Vec::new(),
            reset_during_spawn: true,
        };
        let remote = host.remote_session().unwrap();
        state(|c| {
            c.scope = "previous.example#account".into();
            c.own = remote.uuid;
            c.pins = Some(relay_settings::PinStore::default());
            c.party = Some(party::Party::new(&c.scope, 1));
        });
        assert!(!session_matches(&remote));
        assert!(
            start_network(&mut host)
                .unwrap_err()
                .contains("session changed")
        );
        state(|c| c.scope = remote.scope());
        assert!(session_matches(&remote));
        assert!(
            start_network(&mut host)
                .unwrap_err()
                .contains("session changed")
        );
        assert!(state(|c| c.network.is_none() && c.scope.is_empty()));
        crate::client_state::reset();
    }

    #[test]
    fn removal_uses_the_selected_uuid_and_declining_does_not_pin_a_new_friend() {
        let _serial = crate::client_state::TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::client_state::reset();
        let mut host = Fake {
            tab: vec![(4, "Sam".into())],
            notices: Vec::new(),
            features: Vec::new(),
            reset_during_spawn: false,
        };
        let scope = host.remote_session().unwrap().scope();
        let root = std::env::temp_dir().join(format!(
            "draimhorizon-social-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let mut local = party::Party::new(&scope, 1);
        for uuid in [2, 3] {
            let mut other = party::Party::new(&scope, uuid as u64);
            let invite = other.invite(1, "Me", 0).unwrap().remove(0).body;
            local.receive(uuid, "Alex", &invite, 0).unwrap();
            local.accept(uuid, 0).unwrap();
        }
        state(|c| {
            c.scope = scope.clone();
            c.own = 1;
            c.root = root.clone();
            c.party = Some(local);
            c.pins = Some(relay_settings::PinStore::default());
        });
        assert!(party_command(&mut host, &["remove", "Alex"]).is_err());
        party_command(&mut host, &["remove", &format!("{:032x}", 2)]).unwrap();
        assert_eq!(state(|c| c.party.as_ref().unwrap().friends()[0].uuid), 3);
        let peer = Peer {
            uuid: 4,
            name: "Sam".into(),
            code: "c".repeat(24),
        };
        state(|c| {
            c.connected = true;
            c.peers = vec![peer.clone()];
        });
        let mut other = party::Party::new(&scope, 4);
        let invite = other.invite(1, "Me", 0).unwrap().remove(0).body;
        receive(&mut host, peer.clone(), invite, &[(4, "Sam".into())]);
        let pending = state(|c| {
            let time = now(c);
            c.party.as_mut().unwrap().pending(time)
        });
        assert_eq!(pending.len(), 1);
        party_command(&mut host, &["decline", &peer.code]).unwrap();
        let pending = state(|c| {
            let time = now(c);
            c.party.as_mut().unwrap().pending(time)
        });
        assert!(pending.is_empty());
        assert!(state(|c| c.pins.as_ref().unwrap().get(&scope, 4).is_none()));
        assert!(state(|c| c.controls.iter().any(|frame| frame_kind(
            &frame.body
        )
        .as_deref()
            == Some("n"))));
        assert_eq!(state(|c| c.party.as_ref().unwrap().friends().len()), 1);
        crate::client_state::reset();
        std::fs::remove_dir_all(root).unwrap();
    }
}
