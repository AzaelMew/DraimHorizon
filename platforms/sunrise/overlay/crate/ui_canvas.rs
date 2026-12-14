//! The shared presentation layer (rounded panels, themed fills, Lucide icons, buttons, tooltips)
//! drawn into a [`Canvas`] for the public Sunrise path. Shapes and colours follow the native
//! `ui_view` exactly, so a card or control looks the same on either client.
use crate::{
    gui_canvas::{Canvas, Measure},
    ui_style::{self as style, Icon},
};
use mod_api::GuiVertex;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

/// The colours the native layer re-tints to the theme: text whites become the text colour and
/// muted greys the muted colour, so every view's literal colours follow the palette.
pub fn ink(rgb: u32) -> u32 {
    match rgb & 0xffffff {
        0xffffff | 0xe6edf5 | 0xe0e8f0 | 0xe4edf6 | 0xe3e9ed | 0xe6edf3 | 0xd0dfe8 | 0xe1e9f5
        | 0xe7eaf2 | 0xe0e7f0 => style::TEXT,
        0x8995a5 | 0x9fadb9 | 0x8194a6 | 0x8da5b8 | 0x8fa9bb | 0x94b5ca | 0x7e899f | 0x879bad
        | 0x8196aa | 0x8ea3b7 => style::MUTED,
        _ => rgb & 0xffffff,
    }
}

fn dark(rgb: u32) -> bool {
    let [_, r, g, b] = rgb.to_be_bytes();
    r < 90 && g < 100 && b < 115
}

fn finite_area(rect: [f32; 4]) -> bool {
    rect.iter().all(|n| n.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0
}

struct Hover {
    over: f32,
    selected: f32,
    last: Instant,
}

static HOVER: Mutex<Option<HashMap<u64, Hover>>> = Mutex::new(None);

fn hover_key(text: &str, rect: [f32; 4]) -> u64 {
    text.bytes()
        .chain(rect.into_iter().flat_map(|n| n.to_bits().to_le_bytes()))
        .fold(0xcbf29ce484222325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
        })
}

/// One frame's drawing with the player's appearance and the client font.
pub struct Ui<'a> {
    pub canvas: &'a mut Canvas,
    pub measure: &'a dyn Measure,
    pub prefs: style::Preferences,
}

impl Ui<'_> {
    pub fn width(&self, text: &str) -> f32 {
        self.measure.width(text)
    }

    /// A flat rectangle in exact ARGB, never re-tinted.
    pub fn rect(&mut self, rect: [f32; 4], argb: u32) {
        if finite_area(rect) {
            self.canvas.fill(rect, argb);
        }
    }

    /// A vertical gradient in exact ARGB, top to bottom.
    pub fn gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
        if finite_area(rect) {
            self.canvas.gradient(rect, top, bottom);
        }
    }

    /// A rounded rectangle as a triangle fan from its centre.
    pub fn rounded(&mut self, rect: [f32; 4], radius: f32, argb: u32) {
        let points = style::perimeter(rect, radius);
        if points.is_empty() {
            return;
        }
        let center = GuiVertex {
            pos: [rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5],
            argb,
        };
        let triangles: Vec<_> = (0..points.len())
            .map(|i| {
                [
                    center,
                    GuiVertex {
                        pos: points[i],
                        argb,
                    },
                    GuiVertex {
                        pos: points[(i + 1) % points.len()],
                        argb,
                    },
                ]
            })
            .collect();
        self.canvas.triangles(&triangles);
    }

    /// The themed fill: accent placeholders take the player's accent, and dark panels become
    /// rounded surfaces with the appearance's opacity and shadow. Other colours are exact.
    pub fn fill(&mut self, rect: [f32; 4], argb: u32) {
        let p = self.prefs;
        let rgb = argb & 0xffffff;
        let a = (argb >> 24) & 255;
        let argb = if matches!(
            rgb,
            0x8b7bff | 0xb2a5ff | 0x739eac | 0x6bbdb1 | 0x72cbb5 | 0x87b6ea
        ) {
            ((a * 3 / 5) << 24) | p.accent.color()
        } else {
            argb
        };
        if !finite_area(rect) {
            return;
        }
        if matches!(rgb, 0x080b12 | 0x071017) {
            self.canvas.fill(rect, 0x300b111b);
            return;
        }
        if dark(rgb) && rect[2] >= 24.0 && rect[3] >= 10.0 {
            let tone = if matches!(
                rgb,
                0x354e62 | 0x354c62 | 0x45647b | 0x40546a | 0x465970 | 0x494d5d | 0x34364c
            ) {
                style::mix(style::SURFACE, p.accent.color(), 0.24)
            } else if rgb == 0x111520 || rgb == 0x101a25 {
                style::BACKGROUND
            } else {
                style::SURFACE
            };
            let alpha = ((a as f32 * p.alpha()).round() as u32).clamp(0, 255);
            if p.shadows && rect[2] > 120.0 && rect[3] > 60.0 {
                self.rounded(
                    [rect[0] - 2.0, rect[1] + 2.0, rect[2] + 4.0, rect[3] + 3.0],
                    7.0,
                    0x1b050b13,
                );
            }
            self.rounded(
                rect,
                if rect[3] > 40.0 { 7.0 } else { 4.0 },
                (alpha << 24) | tone,
            );
            return;
        }
        self.canvas.fill(rect, argb);
    }

    /// Text in the theme's ink, `alpha` 0 to 1.
    pub fn text(&mut self, value: &str, at: [f32; 2], rgb: u32, alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
        self.canvas.text(value, at, (a << 24) | ink(rgb), false);
    }

    /// `value` cut with an ellipsis to fit `width`.
    pub fn clip(&self, value: &str, width: f32) -> String {
        if width <= 0.0 {
            return String::new();
        }
        if self.width(value) <= width {
            return value.into();
        }
        let ellipsis = self.width("…");
        let mut out = String::new();
        for c in value.chars() {
            out.push(c);
            if self.width(&out) + ellipsis > width {
                out.pop();
                break;
            }
        }
        out.push('…');
        out
    }

    pub fn icon(&mut self, kind: Icon, rect: [f32; 4], rgb: u32) {
        self.icon_tinted(kind, rect, 0xff000000 | rgb);
    }

    /// A Lucide icon on the shared 12-unit grid: each stroke a thin quad.
    pub fn icon_tinted(&mut self, kind: Icon, rect: [f32; 4], argb: u32) {
        for &[x0, y0, x1, y1] in style::strokes(kind) {
            let a = [rect[0] + x0 / 12.0 * rect[2], rect[1] + y0 / 12.0 * rect[3]];
            let b = [rect[0] + x1 / 12.0 * rect[2], rect[1] + y1 / 12.0 * rect[3]];
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let length = (dx * dx + dy * dy).sqrt().max(0.001);
            let width = 0.52;
            let nx = -dy / length * width;
            let ny = dx / length * width;
            self.canvas.quad(
                [
                    [a[0] + nx, a[1] + ny],
                    [b[0] + nx, b[1] + ny],
                    [b[0] - nx, b[1] - ny],
                    [a[0] - nx, a[1] - ny],
                ],
                argb,
            );
        }
    }

    /// The shared text button: border, raised body, selection bar and hover underline, eased.
    /// Icon and switch labels of the native button are not drawn here yet.
    pub fn button(&mut self, rect: [f32; 4], label: &str, selected: bool, mouse: [f32; 2]) {
        let p = self.prefs;
        let target = style::contains(rect, mouse);
        let (hover, active) = {
            let mut map = HOVER.lock().unwrap_or_else(|e| e.into_inner());
            let map = map.get_or_insert_with(HashMap::new);
            let key = hover_key(label, rect);
            if map.len() >= 2048 && !map.contains_key(&key) {
                map.retain(|_, h| h.last.elapsed() < Duration::from_secs(2));
            }
            let h = map.entry(key).or_insert_with(|| Hover {
                over: 0.0,
                selected: 0.0,
                last: Instant::now(),
            });
            let dt = h.last.elapsed().as_secs_f32();
            h.last = Instant::now();
            h.over = style::approach(h.over, if target { 1.0 } else { 0.0 }, dt, p.motion);
            h.selected =
                style::approach(h.selected, if selected { 1.0 } else { 0.0 }, dt, p.motion);
            (h.over, h.selected)
        };
        let danger = label.contains("Удалить")
            || label.contains("Delete")
            || matches!(label, "Отклонить" | "Decline")
            || label.contains("Очистить");
        let accent = if danger {
            style::BAD
        } else if matches!(label, "Принять" | "Accept" | "Готово" | "Done") {
            style::GOOD
        } else {
            p.accent.color()
        };
        let base = style::mix(style::SURFACE, style::RAISED, 0.32 + hover * 0.4);
        let rgb = style::mix(base, accent, (active * 0.10 + hover * 0.04).min(0.14));
        let a = ((p.alpha() + 0.04).min(0.98) * 255.0) as u32;
        let border = style::mix(style::BORDER, accent, (active + hover * 0.6).min(1.0));
        self.rounded(rect, 4.0, (a << 24) | border);
        self.rounded(
            [rect[0] + 0.75, rect[1] + 0.75, rect[2] - 1.5, rect[3] - 1.5],
            3.25,
            (a << 24) | rgb,
        );
        if selected {
            self.rounded(
                [rect[0] + 1.0, rect[1] + 4.0, 2.0, (rect[3] - 8.0).max(2.0)],
                1.0,
                0xff000000 | accent,
            );
        }
        if target {
            self.rounded(
                [
                    rect[0] + 4.0,
                    rect[1] + rect[3] - 1.0,
                    (rect[2] - 8.0).max(1.0),
                    1.0,
                ],
                0.5,
                0x50000000 | accent,
            );
        }
        let value = self.clip(label, rect[2] - 11.0);
        self.text(
            &value,
            [rect[0] + 6.0, rect[1] + (rect[3] - 8.0) * 0.5],
            style::TEXT,
            1.0,
        );
    }

    /// A word-wrapped tooltip beside the cursor, kept on screen.
    pub fn tooltip(&mut self, value: &str, mouse: [f32; 2]) {
        let [width, height] = self.canvas.size();
        let max = (width - 24.0).clamp(80.0, 260.0);
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in value.split_whitespace() {
            let next = if line.is_empty() {
                word.into()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && self.width(&next) > max {
                lines.push(line);
                line = word.into();
            } else {
                line = next;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        let w = lines.iter().map(|s| self.width(s)).fold(0.0, f32::max) + 12.0;
        let h = lines.len() as f32 * 11.0 + 10.0;
        let x = (mouse[0] + 8.0).min(width - w - 4.0).max(4.0);
        let y = (mouse[1] + 14.0).min(height - h - 4.0).max(4.0);
        self.rounded([x, y, w, h], 4.0, 0xf2263446);
        for (i, line) in lines.iter().enumerate() {
            self.text(line, [x + 6.0, y + 5.0 + i as f32 * 11.0], style::TEXT, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui_canvas::Op;

    struct Fixed;
    impl Measure for Fixed {
        fn width(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 6.0
        }
    }

    fn ui_ops(draw: impl FnOnce(&mut Ui<'_>)) -> Vec<Op> {
        let mut canvas = Canvas::new([320.0, 240.0]);
        let mut ui = Ui {
            canvas: &mut canvas,
            measure: &Fixed,
            prefs: style::Preferences::default(),
        };
        draw(&mut ui);
        canvas.finish()
    }

    #[test]
    fn theme_text_ink_and_alpha() {
        let ops = ui_ops(|ui| ui.text("hi", [1.0, 2.0], 0xe7eaf2, 0.5));
        let [Op::Text { argb, at, .. }] = ops.as_slice() else {
            panic!("{ops:?}");
        };
        assert_eq!(*at, [1.0, 2.0]);
        assert_eq!(*argb, 0x7f000000 | style::TEXT);
    }

    #[test]
    fn dark_panels_become_rounded_surfaces_and_bright_fills_stay_exact() {
        let ops = ui_ops(|ui| {
            ui.fill([0.0, 0.0, 40.0, 20.0], 0xff151a26);
            ui.fill([0.0, 0.0, 2.0, 20.0], 0xffa2d0b7);
        });
        assert!(
            matches!(&ops[0], Op::Triangles(t) if t.iter().all(|t| t[0].argb & 0xffffff == style::SURFACE))
        );
        assert!(matches!(
            ops[1],
            Op::Fill {
                argb: 0xffa2d0b7,
                ..
            }
        ));
    }

    #[test]
    fn icons_stay_inside_their_box() {
        let ops = ui_ops(|ui| ui.icon(Icon::Info, [10.0, 10.0, 12.0, 12.0], 0xffffff));
        let [Op::Triangles(triangles)] = ops.as_slice() else {
            panic!("{ops:?}");
        };
        assert!(!triangles.is_empty());
        assert!(
            triangles
                .iter()
                .flatten()
                .all(|v| { (9.0..=23.0).contains(&v.pos[0]) && (9.0..=23.0).contains(&v.pos[1]) })
        );
    }

    #[test]
    fn clip_ends_in_an_ellipsis_within_the_width() {
        let ops = ui_ops(|ui| {
            let cut = ui.clip("abcdefghij", 30.0);
            assert!(cut.ends_with('…'));
            assert!(ui.width(&cut) <= 30.0);
            assert_eq!(ui.clip("abc", 30.0), "abc");
        });
        assert!(ops.is_empty());
    }
}
