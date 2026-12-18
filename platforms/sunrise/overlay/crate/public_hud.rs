//! The HUD's world markers on the public Sunrise path: the player's own waypoints and online
//! friends, projected with the frame's camera and drawn through the public canvas from
//! `render_gui_post`, as the native HUD draws them (faces with a distance hint at the crosshair,
//! Lucide waypoint icons, scaled and clipped labels).
use crate::{
    gui_canvas::{self, Canvas, HostMeasure},
    hud_markers, overlay as model,
    ui_canvas::Ui,
    ui_style::Icon,
    waypoints::MarkerKind,
};
use mod_api::{ClientHost, DrawContext, HudMode};

const ID: &str = "draimhorizon";
/// At most this many markers a frame, as natively.
const MARKER_LIMIT: usize = 96;

/// The Lucide icon of a waypoint kind, as the native waypoint view maps it.
pub fn icon(kind: MarkerKind) -> Icon {
    match kind {
        MarkerKind::Pin => Icon::Pin,
        MarkerKind::Home => Icon::Home,
        MarkerKind::Portal => Icon::Portal,
        MarkerKind::Chest => Icon::Chest,
        MarkerKind::Star => Icon::Star,
    }
}

/// The local player's position and dimension.
fn player(host: &dyn ClientHost) -> Option<([f64; 3], String)> {
    let player = host.local_player()?;
    let position = player.entity().position(host)?;
    let dimension = player.dimension(host)?.to_string();
    Some((position, dimension))
}

/// Relay peers active in this session, read on the client tick (the reads need the mutable host
/// that drawing does not get) and kept for the frames until the next tick.
static PEERS: std::sync::Mutex<Vec<u128>> = std::sync::Mutex::new(Vec::new());

/// Once a client tick: refresh the active peers the markers are filtered by.
pub fn tick(host: &mut dyn ClientHost) {
    let peers = if host.on(ID) { peers(host) } else { Vec::new() };
    *PEERS.lock().unwrap_or_else(|e| e.into_inner()) = peers;
}

fn peers(host: &mut dyn ClientHost) -> Vec<u128> {
    let connected =
        crate::client_state::state(|c| c.relay != crate::client_state::Relay::Off && c.connected);
    if !connected {
        return Vec::new();
    }
    crate::relay_dispatch::active_peers(&mut crate::public_session::PublicSession(host))
        .into_iter()
        .map(|(uuid, _)| uuid)
        .collect()
}

/// `render_gui_post`: draw the markers over the finished HUD.
pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext) {
    if !host.on(ID) || host.hud_mode() != HudMode::AllVisible {
        return;
    }
    let Some(camera) = host.camera() else {
        return;
    };
    let Some((position, dimension)) = player(host) else {
        return;
    };
    // Claim memory has no public adapter yet, so no friend territory counts as remembered.
    let peers = PEERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let (_, markers, _) = hud_markers::visuals(position, &dimension, &peers, |_| false);
    if markers.is_empty() {
        return;
    }
    let language = crate::public_chat::state(|s| s.settings.language);
    let measure = HostMeasure(host);
    let prefs = crate::public_chat::settings(host).appearance;
    let grabbed = host.pointer_grabbed();
    let cursor = host.cursor();
    let _ = draw.draw_gui(&mut |canvas| {
        let viewport = canvas.size();
        let mut recording = Canvas::new(viewport);
        let mut ui = Ui {
            canvas: &mut recording,
            measure: &measure,
            prefs,
        };
        let mouse = if grabbed {
            [viewport[0] / 2.0, viewport[1] / 2.0]
        } else {
            cursor
        };
        paint(
            &mut ui,
            &markers,
            (
                camera.position,
                camera.yaw,
                camera.pitch,
                camera.fov_degrees,
            ),
            position,
            &dimension,
            mouse,
            language,
        );
        gui_canvas::replay(&recording.finish(), canvas);
        Ok(())
    });
}

type CameraPose = ([f64; 3], f32, f32, f32);

fn paint(
    ui: &mut Ui<'_>,
    markers: &[model::Marker],
    (camera, yaw, pitch, fov): CameraPose,
    position: [f64; 3],
    dimension: &str,
    mouse: [f32; 2],
    language: crate::language::Language,
) {
    let viewport = ui.canvas.size();
    for marker in markers.iter().take(MARKER_LIMIT) {
        if !marker.alpha.is_finite() || marker.alpha <= 0.0 {
            continue;
        }
        let Some([x, y]) = model::project(camera, yaw, pitch, fov, viewport, marker.position)
        else {
            continue;
        };
        if let Some(uuid) = marker.player {
            let alpha = (marker.alpha.clamp(0.15, 1.0) * 255.0) as u32;
            let x = (x - 6.0).clamp(1.0, (viewport[0] - 13.0).max(1.0));
            let y = (y - 6.0).clamp(1.0, (viewport[1] - 13.0).max(1.0));
            ui.fill([x - 1.0, y - 1.0, 14.0, 14.0], (alpha << 24) | 0x77c7ef);
            ui.canvas
                .face(uuid, [x, y], 12.0, true, (alpha << 24) | 0xffffff);
            if (mouse[0] - (x + 6.0)).abs() < 8.0 && (mouse[1] - (y + 6.0)).abs() < 8.0 {
                let distance = crate::waypoints::distance(marker.position, position)
                    .unwrap_or(marker.distance);
                let text = format!("{distance:.0} {}", language.text("м", "m"));
                let width = ui.width(&text) + 8.0;
                let left = (x + 6.0 - width / 2.0).clamp(1.0, (viewport[0] - width - 1.0).max(1.0));
                let top = (y + 15.0).min(viewport[1] - 13.0);
                ui.fill([left, top, width, 12.0], 0xdd10202c);
                ui.text(&text, [left + 4.0, top + 2.0], 0xbce8d7, 1.0);
            }
            continue;
        }
        let Some(distance) = model::distance_label(marker.distance) else {
            continue;
        };
        let alpha = (marker.alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        if alpha == 0 {
            continue;
        }
        let Some(layout) = model::marker_layout(viewport, [x, y]) else {
            continue;
        };
        let kind = hud_markers::waypoint_kind(dimension, [marker.position[0], marker.position[2]]);
        ui.icon_tinted(icon(kind), layout.icon, (alpha << 24) | marker.color);
        let [left, top, width, height] = layout.bounds;
        let center_x = left + width / 2.0;
        for (label, line_y, color) in [
            (
                marker.label.as_str(),
                top,
                (alpha << 24) | (marker.color & 0xffffff),
            ),
            (distance.as_str(), top + 8.0, (alpha << 24) | 0xe1e1e1),
        ] {
            let label = model::marker_label(label, |s| ui.width(s));
            let text_width = ui.width(&label);
            ui.canvas.push_clip([left, top, left + width, top + height]);
            ui.canvas.push_scale(
                [center_x, line_y],
                [model::MARKER_TEXT_SCALE, model::MARKER_TEXT_SCALE],
            );
            // Exact colour with a shadow, as the native label; the theme never re-tints it.
            ui.canvas
                .text(&label, [center_x - text_width / 2.0, line_y], color, true);
            ui.canvas.pop();
            ui.canvas.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_canvas::{Measure, Op};
    use crate::ui_style as style;

    struct Fixed;
    impl Measure for Fixed {
        fn width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
    }

    fn ops(markers: &[model::Marker], mouse: [f32; 2]) -> Vec<Op> {
        let mut canvas = Canvas::new([320.0, 240.0]);
        let mut ui = Ui {
            canvas: &mut canvas,
            measure: &Fixed,
            prefs: style::Preferences::default(),
        };
        // Looking south (+Z) from the origin.
        paint(
            &mut ui,
            markers,
            ([0.0, 0.0, 0.0], 0.0, 0.0, 70.0),
            [0.0, 0.0, 0.0],
            "minecraft:overworld",
            mouse,
            crate::language::Language::English,
        );
        canvas.finish()
    }

    fn texts(ops: &[Op], out: &mut Vec<String>) {
        for op in ops {
            match op {
                Op::Text { text, .. } => out.push(text.clone()),
                Op::Scope { children, .. } => texts(children, out),
                _ => {}
            }
        }
    }

    #[test]
    fn waypoints_in_view_get_a_label_and_distance_and_those_behind_do_not() {
        let ahead = model::Marker {
            player: None,
            label: "Base".into(),
            position: [0.0, 0.0, 40.0],
            color: 0xffcc55,
            alpha: 1.0,
            distance: 40.0,
        };
        let behind = model::Marker {
            position: [0.0, 0.0, -40.0],
            label: "Behind".into(),
            ..ahead.clone()
        };
        let mut drawn = Vec::new();
        texts(&ops(&[ahead, behind], [0.0, 0.0]), &mut drawn);
        assert!(drawn.iter().any(|t| t == "Base"), "{drawn:?}");
        assert!(drawn.iter().any(|t| t.contains("40")), "{drawn:?}");
        assert!(!drawn.iter().any(|t| t == "Behind"), "{drawn:?}");
    }

    #[test]
    fn a_friend_shows_a_face_and_its_distance_only_at_the_crosshair() {
        let friend = model::Marker {
            player: Some(7),
            label: "Alex".into(),
            position: [0.0, 0.0, 20.0],
            color: 0x55bbff,
            alpha: 1.0,
            distance: 20.0,
        };
        let away = ops(std::slice::from_ref(&friend), [0.0, 0.0]);
        assert!(away.iter().any(|op| matches!(op, Op::Face { uuid: 7, .. })));
        let mut drawn = Vec::new();
        texts(&away, &mut drawn);
        assert!(drawn.is_empty(), "{drawn:?}");
        let mut drawn = Vec::new();
        texts(&ops(&[friend], [160.0, 120.0]), &mut drawn);
        assert_eq!(drawn, ["20 m"]);
    }
}
