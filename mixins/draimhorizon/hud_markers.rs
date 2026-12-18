// The HUD's world markers and friend rows, shared by the native adapter and the public Sunrise HUD:
// the player's own waypoints in this dimension and, while the relay is on, online friends' last
// status from the party. Reads the shared client state only.
use crate::claims;
use crate::client_state::{Relay, state};
use crate::overlay;
use crate::relay_dispatch::now;
use crate::waypoints;

/// `(friend rows, markers, friend territories)` for a player at `position` in `dimension`.
/// `peers` are the relay peers active in this session; `remembered` says whether claim memory
/// already holds a friend's territory, which is then not repeated.
pub fn visuals(
    position: [f64; 3],
    dimension: &str,
    peers: &[u128],
    remembered: impl Fn(u128) -> bool,
) -> (
    Vec<overlay::FriendRow>,
    Vec<overlay::Marker>,
    Vec<claims::Claim>,
) {
    state(|c| {
        let mut rows = Vec::new();
        let mut markers = Vec::new();
        let mut territories = Vec::new();
        if let Some(store) = &c.waypoints {
            for w in store.list(&c.scope, dimension) {
                if let Some(distance) = w.distance_from(position) {
                    markers.push(overlay::Marker {
                        player: None,
                        label: w.name.clone(),
                        position: w.position,
                        color: w.color,
                        alpha: w.opacity_from(position).unwrap_or(0.0),
                        distance,
                    });
                }
            }
        }
        if c.relay != Relay::Off
            && let Some(p) = &c.party
        {
            let time = now(c);
            for friend in p.online(peers, time) {
                if friend.uuid == c.own {
                    continue;
                }
                if !remembered(friend.uuid) {
                    territories.extend(friend.claims.clone().unwrap_or_default().into_iter().map(
                        |c| claims::Claim {
                            dimension: c.dimension,
                            x: c.x,
                            z: c.z,
                        },
                    ));
                }
                rows.push(overlay::FriendRow {
                    name: friend.name.clone(),
                    health_percent: Some(friend.health_percent.round().clamp(0.0, 100.0) as u8),
                });
                if friend.snapshot.dimension == dimension
                    && let Some(distance) = waypoints::distance(friend.snapshot.position, position)
                {
                    let mut anchor = friend.snapshot.position;
                    anchor[1] += 2.3;
                    markers.push(overlay::Marker {
                        player: Some(friend.uuid),
                        label: friend.name.clone(),
                        position: anchor,
                        color: 0x55bbff,
                        alpha: waypoints::opacity(distance),
                        distance,
                    });
                }
            }
        }
        c.cached_at = now(c);
        c.cached_territories = territories.clone();
        (rows, markers, territories)
    })
}

/// The marker kind of the player's own waypoint at a horizontal position, else a pin.
pub fn waypoint_kind(dimension: &str, position: [f64; 2]) -> waypoints::MarkerKind {
    state(|c| {
        c.waypoints
            .as_ref()
            .and_then(|store| {
                store
                    .list(&c.scope, dimension)
                    .into_iter()
                    .find(|w| {
                        (w.position[0] - position[0]).abs() < 0.01
                            && (w.position[2] - position[1]).abs() < 0.01
                    })
                    .map(|w| w.kind)
            })
            .unwrap_or(waypoints::MarkerKind::Pin)
    })
}
