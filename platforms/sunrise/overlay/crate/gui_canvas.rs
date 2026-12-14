//! A recorded GUI drawing for the public Sunrise path.
//!
//! The shared views draw rectangles, gradients, triangle shapes (rounded panels, Lucide icon
//! strokes), text, player faces and textures, inside nested clips and scales. Horizon's route
//! records those into a vertex batch; this is the public route's equivalent. A frame's drawing
//! is recorded into owned [`Op`]s, which can be built outside a draw callback (and unit tested),
//! then [`replay`]ed into the `GuiCanvas` a `render_gui_post`, `gui_layer_pre` or
//! `screen_render_post` listener is lent. Clips become canvas scissors and scales become poses,
//! so the canvas, not the mod, clips text and textures.
use mod_api::client::hud_layout::PoseOp;
use mod_api::{ClientHost, GuiBlitRegion, GuiCanvas, GuiDrawError, GuiVertex, Identifier, Text};

/// One recorded draw.
#[derive(Debug, PartialEq)]
pub enum Op {
    /// Untextured triangles, colours blended per corner.
    Triangles(Vec<[GuiVertex; 3]>),
    Fill {
        rect: [f32; 4],
        argb: u32,
    },
    Gradient {
        rect: [f32; 4],
        top: u32,
        bottom: u32,
    },
    /// Unstyled text: the line's own legacy formatting still applies.
    Text {
        text: String,
        at: [f32; 2],
        argb: u32,
        shadow: bool,
    },
    /// A styled component, such as a server chat line with its colours.
    Styled {
        text: Text,
        at: [f32; 2],
        argb: u32,
        shadow: bool,
    },
    Face {
        uuid: u128,
        at: [f32; 2],
        size: f32,
        hat: bool,
        argb: u32,
    },
    /// A dynamic texture or a texture resource, `uv`/`src` in its `tex` pixels.
    Texture {
        id: String,
        dst: [f32; 4],
        uv: [f32; 2],
        src: [i32; 2],
        tex: [i32; 2],
        argb: u32,
    },
    /// Children drawn with `pose` applied and, when set, clipped to `scissor` (`[x, y, w, h]`
    /// in the enclosing coordinates).
    Scope {
        pose: Vec<PoseOp>,
        scissor: Option<[f32; 4]>,
        children: Vec<Op>,
    },
}

/// Upper bound on recorded draws a frame, against runaway layout loops: past it, draws are
/// counted as dropped instead of growing the list.
pub const MAX_OPS: usize = 32_768;

struct Frame {
    pose: Vec<PoseOp>,
    scissor: Option<[f32; 4]>,
    ops: Vec<Op>,
}

/// Records one drawing group. Scopes nest; [`Self::finish`] closes any left open.
pub struct Canvas {
    size: [f32; 2],
    frames: Vec<Frame>,
    count: usize,
    dropped: usize,
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

impl Canvas {
    /// A drawing for a GUI `size` GUI pixels wide and high.
    pub fn new(size: [f32; 2]) -> Self {
        Self {
            size,
            frames: vec![Frame {
                pose: Vec::new(),
                scissor: None,
                ops: Vec::new(),
            }],
            count: 0,
            dropped: 0,
        }
    }

    pub fn size(&self) -> [f32; 2] {
        self.size
    }

    /// Draws refused for non-finite geometry or past [`MAX_OPS`].
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    fn push(&mut self, op: Op) {
        if self.count >= MAX_OPS {
            self.dropped += 1;
            return;
        }
        self.count += 1;
        let ops = &mut self.frames.last_mut().expect("root frame").ops;
        // Consecutive triangle runs share one canvas call.
        if let (Op::Triangles(new), Some(Op::Triangles(last))) = (&op, ops.last_mut()) {
            last.extend_from_slice(new);
            return;
        }
        ops.push(op);
    }

    pub fn fill(&mut self, rect: [f32; 4], argb: u32) {
        if !finite(&rect) || rect[2] <= 0.0 || rect[3] <= 0.0 || argb >> 24 == 0 {
            if !finite(&rect) {
                self.dropped += 1;
            }
            return;
        }
        self.push(Op::Fill { rect, argb });
    }

    pub fn gradient(&mut self, rect: [f32; 4], top: u32, bottom: u32) {
        if !finite(&rect) || rect[2] <= 0.0 || rect[3] <= 0.0 {
            if !finite(&rect) {
                self.dropped += 1;
            }
            return;
        }
        self.push(Op::Gradient { rect, top, bottom });
    }

    /// A one-colour quad from four corners in order, as the batch's `fill_quad`.
    pub fn quad(&mut self, corners: [[f32; 2]; 4], argb: u32) {
        let v = |pos| GuiVertex { pos, argb };
        self.triangles(&[
            [v(corners[0]), v(corners[1]), v(corners[2])],
            [v(corners[0]), v(corners[2]), v(corners[3])],
        ]);
    }

    pub fn triangles(&mut self, triangles: &[[GuiVertex; 3]]) {
        if triangles.is_empty() {
            return;
        }
        if !triangles.iter().flatten().all(|v| finite(&v.pos)) {
            self.dropped += 1;
            return;
        }
        self.push(Op::Triangles(triangles.to_vec()));
    }

    pub fn text(&mut self, text: &str, at: [f32; 2], argb: u32, shadow: bool) {
        if text.is_empty() || argb >> 24 == 0 {
            return;
        }
        if !finite(&at) {
            self.dropped += 1;
            return;
        }
        self.push(Op::Text {
            text: text.to_owned(),
            at,
            argb,
            shadow,
        });
    }

    pub fn styled(&mut self, text: Text, at: [f32; 2], argb: u32, shadow: bool) {
        if argb >> 24 == 0 {
            return;
        }
        if !finite(&at) {
            self.dropped += 1;
            return;
        }
        self.push(Op::Styled {
            text,
            at,
            argb,
            shadow,
        });
    }

    pub fn face(&mut self, uuid: u128, at: [f32; 2], size: f32, hat: bool, argb: u32) {
        if !finite(&[at[0], at[1], size]) || size <= 0.0 {
            self.dropped += 1;
            return;
        }
        self.push(Op::Face {
            uuid,
            at,
            size,
            hat,
            argb,
        });
    }

    /// The whole of a `tex`-sized texture stretched over `dst`.
    pub fn texture(&mut self, id: &str, dst: [f32; 4], tex: [i32; 2], argb: u32) {
        self.texture_region(id, dst, [0.0, 0.0], tex, tex, argb);
    }

    pub fn texture_region(
        &mut self,
        id: &str,
        dst: [f32; 4],
        uv: [f32; 2],
        src: [i32; 2],
        tex: [i32; 2],
        argb: u32,
    ) {
        if !finite(&dst) || !finite(&uv) || tex[0] == 0 || tex[1] == 0 {
            self.dropped += 1;
            return;
        }
        self.push(Op::Texture {
            id: id.to_owned(),
            dst,
            uv,
            src,
            tex,
            argb,
        });
    }

    /// Clip what follows, until the matching [`Self::pop`], to `[x0, y0, x1, y1]` (the batch's
    /// `clip_since` corners), intersected with any enclosing clip.
    pub fn push_clip(&mut self, [x0, y0, x1, y1]: [f32; 4]) {
        let scissor = [x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0)];
        self.frames.push(Frame {
            pose: Vec::new(),
            scissor: Some(scissor),
            ops: Vec::new(),
        });
    }

    /// Scale what follows by `scale` about `center`, as the batch's `scale_since`.
    pub fn push_scale(&mut self, center: [f32; 2], scale: [f32; 2]) {
        self.frames.push(Frame {
            pose: vec![
                PoseOp::Translate(center[0], center[1]),
                PoseOp::Scale(scale[0], scale[1]),
                PoseOp::Translate(-center[0], -center[1]),
            ],
            scissor: None,
            ops: Vec::new(),
        });
    }

    /// Close the innermost clip or scale. Unbalanced pops are ignored.
    pub fn pop(&mut self) {
        if self.frames.len() < 2 {
            return;
        }
        let frame = self.frames.pop().expect("checked above");
        if frame.ops.is_empty() {
            return;
        }
        if !finite(&frame.scissor.unwrap_or_default())
            || frame.pose.iter().any(|op| match *op {
                PoseOp::Translate(x, y) | PoseOp::Scale(x, y) => !finite(&[x, y]),
                PoseOp::Rotate(angle) => !angle.is_finite(),
            })
        {
            self.dropped += frame.ops.len();
            return;
        }
        self.frames
            .last_mut()
            .expect("root frame")
            .ops
            .push(Op::Scope {
                pose: frame.pose,
                scissor: frame.scissor,
                children: frame.ops,
            });
    }

    /// The recorded draws, with every scope still open closed.
    pub fn finish(mut self) -> Vec<Op> {
        while self.frames.len() > 1 {
            self.pop();
        }
        self.frames.pop().map(|f| f.ops).unwrap_or_default()
    }
}

/// Draw `ops` into `canvas`. A draw the canvas refuses (an unknown texture, say) is skipped and
/// counted, rather than discarding the whole group as `?` would: one missing picture must not
/// blank a screen. Returns how many draws were refused.
pub fn replay(ops: &[Op], canvas: &mut dyn GuiCanvas) -> usize {
    let mut refused = 0;
    for op in ops {
        let result = match op {
            Op::Triangles(triangles) => canvas.triangles(triangles),
            Op::Fill { rect, argb } => canvas.fill(*rect, *argb),
            Op::Gradient { rect, top, bottom } => canvas.fill_gradient(*rect, *top, *bottom),
            Op::Text {
                text,
                at,
                argb,
                shadow,
            } => canvas.text(&Text::literal(text.as_str()), *at, *argb, *shadow),
            Op::Styled {
                text,
                at,
                argb,
                shadow,
            } => canvas.text(text, *at, *argb, *shadow),
            Op::Face {
                uuid,
                at,
                size,
                hat,
                argb,
            } => canvas.player_face(*uuid, *at, *size, *hat, false, *argb),
            Op::Texture {
                id,
                dst,
                uv,
                src,
                tex,
                argb,
            } => match Identifier::parse(id) {
                Ok(id) => canvas.texture(&id, *dst, GuiBlitRegion::new(*uv, *src, *tex), *argb),
                Err(_) => Err(GuiDrawError::UnknownTexture),
            },
            Op::Scope {
                pose,
                scissor,
                children,
            } => {
                let mut inner = 0;
                let result = canvas.scope(pose, *scissor, &mut |child| {
                    inner += replay(children, child);
                    Ok(())
                });
                refused += inner;
                result
            }
        };
        if result.is_err() {
            refused += 1;
        }
    }
    refused
}

/// Text widths for layout, in unscaled GUI pixels.
pub trait Measure {
    fn width(&self, text: &str) -> f32;
}

/// The client's active font, read outside a draw as layout needs.
pub struct HostMeasure<'a>(pub &'a dyn ClientHost);

impl Measure for HostMeasure<'_> {
    fn width(&self, text: &str) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        self.0.text_width(&Text::literal(text)) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quads_become_two_triangles_and_runs_merge() {
        let mut canvas = Canvas::new([320.0, 240.0]);
        canvas.quad([[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]], 0xff102030);
        canvas.quad([[8.0, 0.0], [9.0, 0.0], [9.0, 1.0], [8.0, 1.0]], 0xff405060);
        let ops = canvas.finish();
        assert_eq!(ops.len(), 1, "adjacent triangle runs share one call");
        let Op::Triangles(triangles) = &ops[0] else {
            panic!("triangles expected, got {ops:?}");
        };
        assert_eq!(triangles.len(), 4);
        assert_eq!(triangles[0][0].pos, [0.0, 0.0]);
        assert_eq!(triangles[1][2].pos, [0.0, 4.0]);
        assert_eq!(triangles[3][0].argb, 0xff405060);
    }

    #[test]
    fn clips_and_scales_nest_as_scopes_in_order() {
        let mut canvas = Canvas::new([320.0, 240.0]);
        canvas.fill([0.0, 0.0, 1.0, 1.0], 0xff000000);
        canvas.push_clip([10.0, 20.0, 110.0, 70.0]);
        canvas.text("a", [12.0, 22.0], 0xffffffff, false);
        canvas.push_scale([50.0, 50.0], [0.5, 0.5]);
        canvas.text("b", [40.0, 40.0], 0xffffffff, true);
        canvas.pop();
        canvas.pop();
        canvas.fill([2.0, 2.0, 1.0, 1.0], 0xff000000);
        let ops = canvas.finish();
        assert_eq!(ops.len(), 3);
        let Op::Scope {
            pose,
            scissor,
            children,
        } = &ops[1]
        else {
            panic!("scope expected");
        };
        assert!(pose.is_empty());
        assert_eq!(*scissor, Some([10.0, 20.0, 100.0, 50.0]));
        assert_eq!(children.len(), 2);
        let Op::Scope { pose, scissor, .. } = &children[1] else {
            panic!("nested scale scope expected");
        };
        assert_eq!(scissor, &None);
        assert_eq!(
            pose,
            &vec![
                PoseOp::Translate(50.0, 50.0),
                PoseOp::Scale(0.5, 0.5),
                PoseOp::Translate(-50.0, -50.0)
            ]
        );
    }

    #[test]
    fn finish_closes_open_scopes_and_skips_empty_ones() {
        let mut canvas = Canvas::new([10.0, 10.0]);
        canvas.push_clip([0.0, 0.0, 5.0, 5.0]);
        canvas.push_scale([0.0, 0.0], [2.0, 2.0]);
        canvas.pop();
        canvas.fill([0.0, 0.0, 1.0, 1.0], 0xff000000);
        canvas.pop();
        canvas.pop(); // unbalanced: ignored
        canvas.push_clip([0.0, 0.0, 1.0, 1.0]);
        canvas.text("open", [0.0, 0.0], 0xffffffff, false);
        let ops = canvas.finish();
        assert_eq!(ops.len(), 2, "{ops:?}");
        assert!(matches!(&ops[0], Op::Scope { children, .. } if children.len() == 1));
        assert!(matches!(&ops[1], Op::Scope { children, .. } if children.len() == 1));
    }

    #[test]
    fn invisible_and_non_finite_draws_are_not_recorded() {
        let mut canvas = Canvas::new([10.0, 10.0]);
        canvas.fill([0.0, 0.0, 0.0, 5.0], 0xff000000);
        canvas.fill([0.0, 0.0, 5.0, 5.0], 0x00ffffff);
        canvas.text("", [0.0, 0.0], 0xffffffff, false);
        canvas.text("x", [f32::NAN, 0.0], 0xffffffff, false);
        canvas.quad(
            [[0.0, 0.0], [f32::INFINITY, 0.0], [1.0, 1.0], [0.0, 1.0]],
            0xff000000,
        );
        canvas.texture("dh:map", [0.0, 0.0, 4.0, 4.0], [0, 16], 0xffffffff);
        assert_eq!(canvas.dropped(), 3);
        assert!(canvas.finish().is_empty());
    }

    #[test]
    fn the_op_count_is_bounded() {
        let mut canvas = Canvas::new([10.0, 10.0]);
        for i in 0..MAX_OPS + 5 {
            canvas.text("x", [i as f32, 0.0], 0xffffffff, false);
        }
        assert_eq!(canvas.dropped(), 5);
        assert_eq!(canvas.finish().len(), MAX_OPS);
    }

    /// Records what reaches the canvas; refuses textures, as a missing picture would.
    #[derive(Default)]
    struct Probe {
        log: Vec<String>,
        depth: usize,
    }

    impl GuiCanvas for Probe {
        fn size(&self) -> [f32; 2] {
            [320.0, 240.0]
        }
        fn scope(
            &mut self,
            ops: &[PoseOp],
            scissor: Option<[f32; 4]>,
            draw: &mut dyn FnMut(&mut dyn GuiCanvas) -> Result<(), GuiDrawError>,
        ) -> Result<(), GuiDrawError> {
            self.log
                .push(format!("scope {} {ops:?} {scissor:?}", self.depth));
            self.depth += 1;
            let result = draw(self);
            self.depth -= 1;
            self.log.push("end".into());
            result
        }
        fn fill(&mut self, rect: [f32; 4], _: u32) -> Result<(), GuiDrawError> {
            self.log.push(format!("fill {} {rect:?}", self.depth));
            Ok(())
        }
        fn fill_gradient(&mut self, _: [f32; 4], _: u32, _: u32) -> Result<(), GuiDrawError> {
            self.log.push("gradient".into());
            Ok(())
        }
        fn triangles(&mut self, triangles: &[[GuiVertex; 3]]) -> Result<(), GuiDrawError> {
            self.log.push(format!("triangles {}", triangles.len()));
            Ok(())
        }
        fn text(&mut self, _: &Text, at: [f32; 2], _: u32, _: bool) -> Result<(), GuiDrawError> {
            self.log.push(format!("text {} {at:?}", self.depth));
            Ok(())
        }
        fn text_with_word_wrap(
            &mut self,
            _: &Text,
            _: [f32; 2],
            _: mod_api::TextLayoutSpec,
            _: u32,
            _: bool,
        ) -> Result<mod_api::TextLayoutSize, GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn draw_text_mesh(&mut self, _: mod_api::TextMeshRef, _: u32) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn item(
            &mut self,
            _: &mod_api::ItemStack,
            _: [f32; 2],
            _: i32,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn item_tinted(
            &mut self,
            _: &mod_api::ItemStack,
            _: [f32; 2],
            _: i32,
            _: u32,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn item_decorations(
            &mut self,
            _: &mod_api::ItemStack,
            _: [f32; 2],
            _: Option<&str>,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn blit_sprite(
            &mut self,
            _: &str,
            _: [f32; 4],
            _: Option<mod_api::GuiSpriteRegion>,
            _: u32,
            _: mod_api::client::hud_layout::Blend,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn atlas_sprite(&mut self, _: &str, _: [f32; 4], _: u32) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn fluid(&mut self, _: &mod_api::FluidStack, _: [f32; 4]) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn blit(
            &mut self,
            _: &str,
            _: [f32; 4],
            _: GuiBlitRegion,
            _: u32,
            _: mod_api::client::hud_layout::Blend,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
        fn texture(
            &mut self,
            _: &Identifier,
            _: [f32; 4],
            _: GuiBlitRegion,
            _: u32,
        ) -> Result<(), GuiDrawError> {
            self.log.push("texture".into());
            Err(GuiDrawError::UnknownTexture)
        }
        fn player_face(
            &mut self,
            _: u128,
            _: [f32; 2],
            _: f32,
            _: bool,
            _: bool,
            _: u32,
        ) -> Result<(), GuiDrawError> {
            self.log.push("face".into());
            Ok(())
        }
        fn entity(
            &mut self,
            _: &mod_api::GuiEntity,
            _: mod_api::GuiEntityView,
        ) -> Result<(), GuiDrawError> {
            Err(GuiDrawError::Unavailable)
        }
    }

    #[test]
    fn replay_keeps_order_nests_scopes_and_skips_refusals() {
        let mut canvas = Canvas::new([320.0, 240.0]);
        canvas.fill([0.0, 0.0, 2.0, 2.0], 0xff000000);
        canvas.push_clip([0.0, 0.0, 100.0, 50.0]);
        canvas.texture(
            "draimhorizon:map",
            [0.0, 0.0, 16.0, 16.0],
            [16, 16],
            0xffffffff,
        );
        canvas.text("after", [3.0, 4.0], 0xffffffff, false);
        canvas.pop();
        canvas.face(7, [5.0, 5.0], 8.0, true, 0xffffffff);
        let ops = canvas.finish();
        let mut probe = Probe::default();
        assert_eq!(replay(&ops, &mut probe), 1, "the refused texture alone");
        assert_eq!(
            probe.log,
            [
                "fill 0 [0.0, 0.0, 2.0, 2.0]",
                "scope 0 [] Some([0.0, 0.0, 100.0, 50.0])",
                "texture",
                "text 1 [3.0, 4.0]",
                "end",
                "face",
            ]
        );
    }
}
