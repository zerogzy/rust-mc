//! 模组往世界里提交的几何（openspec 变更 effortless-mod，design.md D6）：`SubmitCustomGeometry` 的触发和画图接口的实现。

use crate::blockitem::Verts;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::modworld::{Mode, ModWorld};
use gfx::EntityVertex;
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::client::event::ClientBus;
use modapi::client::geometry::{SubmitCustomGeometry, SubmitGeometry};
use modapi::client::render::{ItemDisplayContext, Light, Mob, WorldGraphics};
use modapi::{BlockId, Stack};
use sim::player::Player;

/// 带着字体的世界画图接口。
pub struct Geometry<'a> {
    pub base: ModWorld<'a>,
    /// 量字、排字用；没有界面时不画字。
    pub gui: Option<&'a mut Gui>,
}

/// 事件里给模组看的。
pub struct Seen<'a> {
    pub mobs: &'a [Mob],
    pub aimed: u32,
    pub hit: Option<(IVec3, BlockId)>,
    pub player: &'a Player,
    pub held: [Option<Stack>; 2],
}

/// 发一次事件，画的东西加进 `verts`；没有处理器时什么都不做。
pub fn submit(bus: &ClientBus, verts: &mut Verts, gui: Option<&mut Gui>, cam: DVec3, partial_tick: f32, light: &dyn Fn(IVec3) -> Light, seen: Seen) {
    if !bus.has::<SubmitCustomGeometry>() {
        return;
    }
    let mut g = Geometry { base: ModWorld { verts, mode: Mode::Layer, cam_pos: cam }, gui };
    bus.fire::<SubmitCustomGeometry>(&mut SubmitGeometry {
        camera: cam,
        look: seen.player.look_vector(),
        partial_tick,
        light,
        mobs: seen.mobs,
        aimed: seen.aimed,
        hit: seen.hit,
        player: seen.player,
        held: seen.held,
        graphics: &mut g,
    });
}

impl WorldGraphics for Geometry<'_> {
    fn block(&mut self, state: BlockId, pose: Mat4, light: Light) {
        self.base.block(state, pose, light);
    }
    fn item(&mut self, stack: &Stack, display: ItemDisplayContext, pose: Mat4, light: Light) {
        self.base.item(stack, display, pose, light);
    }
    fn entity(&mut self, mob: &Mob, pose: Mat4) {
        self.base.entity(mob, pose);
    }
    fn armor_foil_face(&mut self, q: &modapi::client::baked::WorldQuad) {
        self.base.armor_foil_face(q);
    }
    fn face(&mut self, q: &modapi::client::baked::WorldQuad) {
        self.base.face(q);
    }
    fn face_layered(&mut self, q: &modapi::client::baked::WorldQuad, layers: &[modapi::client::special_model::TintedLayer]) {
        self.base.face_layered(q, layers);
    }
    fn standalone(&mut self, m: modapi::client::baked::StandaloneModel, pose: Mat4, light: Light) {
        self.base.standalone(m, pose, light);
    }
    fn standalone_tinted(&mut self, m: modapi::client::baked::StandaloneModel, pose: Mat4, light: Light, tints: [u32; 2]) {
        self.base.standalone_tinted(m, pose, light, tints);
    }

    fn geo_model(&mut self, m: &modapi::client::geo_model::GeoModel, bones: &[Mat4], shown: &[bool], light: Light) {
        self.base.geo_model(m, bones, shown, light);
    }

    fn block_tinted(&mut self, state: BlockId, pos: IVec3, pose: Mat4, light: Light, color: [f32; 3]) {
        let out = &mut *self.base.verts;
        let (a, b) = (out.solid.len(), out.glass.len());
        crate::live::block(out, state, pos, pose, light, 0.0);
        for v in out.solid[a..].iter_mut().chain(&mut out.glass[b..]) {
            for (c, k) in v.color.iter_mut().zip(color) {
                *c *= k;
            }
        }
    }

    fn quad(&mut self, q: [Vec3; 4], color: [f32; 4]) {
        let normal = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or(Vec3::Y).to_array();
        let out = &mut *self.base.verts;
        let list = if color[3] < 1.0 { &mut out.glass } else { &mut out.solid };
        list.extend([0, 1, 2, 2, 3, 0].map(|i| EntityVertex { pos: q[i].to_array(), uv: [0.0, 0.0], normal, color, light: [1.0, 1.0], info: [4, 0, 3, 0] }));
    }

    fn text_width(&mut self, s: &str) -> i32 {
        self.gui.as_deref_mut().map_or(0, |g| g.text_width(s) as i32)
    }

    fn translate(&mut self, key: &str, args: &[&str]) -> String {
        self.gui.as_deref_mut().map_or_else(|| key.to_owned(), |g| g.fill(key, args))
    }

    fn text(&mut self, s: &str, pose: Mat4, color: u32) {
        self.text_lit(s, pose, color, [1.0, 1.0]);
    }

    fn text_lit(&mut self, s: &str, pose: Mat4, color: u32, light: Light) {
        let Some(gui) = self.gui.as_deref_mut() else { return };
        let w = gui.text_width(s);
        let mut cv = Canvas::new(1.0, gui.atlas.white);
        gui.text(&mut cv, s, -(w / 2.0).floor(), 0.0, color, false);
        let normal = pose.z_axis.truncate().normalize_or(Vec3::Y).to_array();
        self.base.verts.solid.extend(cv.verts.iter().map(|v| EntityVertex {
            pos: pose.transform_point3(Vec3::new(v.pos[0], v.pos[1], 0.0)).to_array(),
            uv: [v.uv[0] / gfx::ATLAS[0] as f32, v.uv[1] / gfx::ATLAS[1] as f32],
            normal,
            color: v.color,
            light,
            info: [3, 0, 2, 0],
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::client::event::ClientEvents;
    use modapi::{Env, ModDef, Prio, build};

    static PAINTER: ModDef = ModDef {
        id: "rmc_test_geometry",
        deps: &[],
        init: |r| {
            r.on_client::<SubmitCustomGeometry>(Prio::Normal, |ev| {
                let at = (DVec3::new(10.0, 64.0, 0.0) - ev.camera).as_vec3();
                let q = [at, at + Vec3::X, at + Vec3::X + Vec3::Y, at + Vec3::Y];
                ev.graphics.quad(q, [1.0, 0.0, 0.0, 0.5]);
                ev.graphics.quad(q, [0.0, 1.0, 0.0, 1.0]);
            });
        },
    };

    /// mod-client-events / 提交自己的几何 / 半透明的四边形
    #[test]
    fn translucent_quads_go_to_the_glass_pass() {
        let hooks = build(&[&PAINTER], &Env::default()).unwrap();
        let mut v = Verts::default();
        let player = Player::new(DVec3::ZERO, sim::player::GameMode::Survival);
        let seen = Seen { mobs: &[], aimed: 0, hit: None, player: &player, held: [const { None }; 2] };
        submit(ClientBus::of(&hooks), &mut v, None, DVec3::new(9.0, 64.0, 0.0), 0.0, &|_| [1.0, 1.0], seen);
        assert_eq!((v.glass.len(), v.solid.len()), (6, 6));
        assert_eq!((v.glass[0].color, v.glass[0].pos), ([1.0, 0.0, 0.0, 0.5], [1.0, 0.0, 0.0]));
        assert_eq!(v.solid[0].color, [0.0, 1.0, 0.0, 1.0]);
    }
}
