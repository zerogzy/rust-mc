//! 画在家具上的东西：盘子里、锅里、砧板上的食物，罐子里装的，水槽里的水，电视画面，门垫的画，吊扇的叶片。

use glam::{Mat4, Vec3};
use modapi::client::baked::{BakedRegistrar, StandaloneModel, WorldQuad, WorldTexture};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{ItemDisplayContext, Light, WorldGraphics};
use modapi::dir::*;
use modapi::{Registrar, Stack, reg};
use std::sync::Arc;

use super::rig::SharedRig;
use crate::bench::{MAT_COLORS, MAT_H, MAT_W};
use crate::home::*;
use crate::table::TABLE;
use crate::tv::CHANNELS;
use crate::{kitchen, shape, water};

/// 登记过的贴图和模型。
struct Art {
    channels: Vec<WorldTexture>,
    water: WorldTexture,
    lava: WorldTexture,
    /// 吊扇的方块名（不带命名空间）和它的叶片。
    blades: Vec<(&'static str, StandaloneModel)>,
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

fn rx(a: f32) -> Mat4 {
    Mat4::from_rotation_x(a.to_radians())
}

fn ry(a: f32) -> Mat4 {
    Mat4::from_rotation_y(a.to_radians())
}

fn rz(a: f32) -> Mat4 {
    Mat4::from_rotation_z(a.to_radians())
}

fn size(k: f32) -> Mat4 {
    Mat4::from_scale(Vec3::splat(k))
}

/// Direction.getRotation：把朝上的转到朝 f。
fn aim(f: usize) -> Mat4 {
    match f {
        UP => Mat4::IDENTITY,
        DOWN => rx(180.0),
        N => rx(90.0) * rz(180.0),
        S => rx(90.0),
        W => rx(90.0) * rz(90.0),
        _ => rx(90.0) * rz(-90.0),
    }
}

/// Direction.get2DDataValue。
fn quarter(f: usize) -> f32 {
    match f {
        S => 0.0,
        W => 1.0,
        N => 2.0,
        _ => 3.0,
    }
}

/// 放着的东西的朝向（Home::rot、Cook::rot 的编号）→ 方向。
fn way(rot: u8) -> usize {
    [S, W, N, E][rot as usize & 3]
}

pub fn rgb(c: u32, a: f32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, a]
}

/// 平底锅、烤架上的：平躺着，翻面时抛起来转一圈半。
#[allow(clippy::too_many_arguments)]
fn food(g: &mut dyn WorldGraphics, s: &Stack, base: Mat4, at: [f32; 3], rot: u8, flip: Option<f32>, flipped: bool, k: f32, light: Light) {
    let t = flip.unwrap_or(0.0);
    let up = if t <= 0.5 { 1.0 - (1.0 - t / 0.5).powi(4) } else { 1.0 - ((t - 0.5) / 0.5).powi(4) };
    let over = if flip.is_none() && flipped { 180.0 } else { -540.0 * t };
    let m = base * shift(at[0], at[1] + up * 0.75, at[2]) * rx(90.0) * rz(90.0 * rot as f32) * rx(over) * size(k);
    g.item(s, ItemDisplayContext::Fixed, m, light);
}

/// 门垫的画：同一行颜色一样的连成一条。m = 门垫平面（x 向右 0..14，z 向下 0..10）→ 相对相机。
fn picture(g: &mut dyn WorldGraphics, image: &[u8], m: &Mat4, light: Light) {
    for y in 0..MAT_H {
        let row = &image[y * MAT_W..(y + 1) * MAT_W];
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            let (a, b) = (x as f32, (x + run.len()) as f32);
            x += run.len();
            if run[0] != 0 {
                let corners = [[a, y as f32], [a, y as f32 + 1.0], [b, y as f32 + 1.0], [b, y as f32]].map(|[x, z]| m.transform_point3(Vec3::new(x, 0.0, z)));
                g.face(&WorldQuad { corners, uv: [[0.0; 2]; 4], texture: None, color: rgb(MAT_COLORS[run[0] as usize & 15], 1.0), light: Some(light), translucent: false });
            }
        }
    }
}

/// 水槽、浴缸里的水面；`id` 是哪一格的方块。
fn fluid(g: &mut dyn WorldGraphics, art: &Art, h: &Home, id: modapi::BlockId, base: Mat4, light: Light) {
    let [x0, y0, z0, x1, y1, z1] = water::surface(id);
    let y = y0 + (y1 - y0) * (h.amount as f32 / water::capacity(id) as f32).min(1.0);
    let lava = h.fluid == water::LAVA;
    let uv = [[x0, z0], [x0, z1], [x1, z1], [x1, z0]];
    g.face(&WorldQuad {
        corners: uv.map(|[x, z]| base.transform_point3(Vec3::new(x, y, z))),
        uv,
        texture: Some(if lava { art.lava } else { art.water }),
        color: if lava { [1.0; 4] } else { rgb(0x3F76E4, 1.0) },
        light: Some(if lava { [1.0, 1.0] } else { light }),
        translucent: !lava,
    });
}

fn emit(g: &mut dyn WorldGraphics, art: &Art, rig: &SharedRig, c: &BlockEntityRenderCtx) {
    let Some(h) = c.data::<Home>() else { return };
    let (p, id, base, light, pt) = (c.pos, c.state, c.pose, c.light, c.partial_tick);
    let f = facing_of(id);
    let has = |i: usize| c.items.get(i).and_then(|s| s.as_ref());
    let fixed = ItemDisplayContext::Fixed;
    match kind(id) {
        K::Dish => {
            if let Some(s) = has(0) {
                g.item(s, fixed, base * shift(0.5, 0.046875, 0.5) * aim(way(h.rot)) * size(0.499), light);
            }
        }
        K::Jar => {
            let mut m = base * shift(0.5, 0.015625, 0.5) * size(0.499);
            for i in 0..shape::slots(K::Jar) {
                if let Some(s) = has(i) {
                    g.item(s, ItemDisplayContext::None, m * aim(f) * ry(180.0), light);
                }
                m = m * shift(0.0, 0.0625, 0.0) * ry(90.0 / 2.01);
            }
        }
        K::Pan => {
            if let Some(s) = has(0) {
                food(g, s, base, [0.5, 0.140625, 0.5], h.rot, rig.lock().flipping(p, 0, pt), h.flipped, 0.4375, light);
            }
        }
        K::Grill => {
            for (i, k) in h.cook.iter().enumerate() {
                if let Some(s) = has(kitchen::COALS + i) {
                    let at = (kitchen::spot(p, i) - p.as_dvec3()).as_vec3().to_array();
                    food(g, s, base, at, k.rot, rig.lock().flipping(p, i as u8, pt), k.flipped, 0.375, light);
                }
            }
            for i in 0..kitchen::COALS {
                if let Some(s) = has(i) {
                    let m = base * shift(0.3 + 0.2 * (i % 3) as f32, 0.85, 0.3 + 0.2 * (i / 3) as f32) * rx(90.0) * ry(10.0) * rz(10.0) * rx(5.0) * size(0.375);
                    g.item(s, fixed, m, light);
                }
            }
        }
        K::Toaster => {
            let n = vec(f).as_vec3() * 0.095;
            let y = if on(id, "powered") { 0.375 } else { 0.4375 };
            for (i, k) in [(0, 1.0), (1, -1.0)] {
                if let Some(s) = has(i) {
                    g.item(s, fixed, base * shift(0.5 + n.x * k, y, 0.5 + n.z * k) * aim(f) * rx(90.0) * size(0.5), light);
                }
            }
        }
        K::Board => {
            let mut m = base * shift(0.5, 0.078125, 0.5) * aim(f) * ry(180.0) * size(0.5);
            for i in 0..shape::slots(K::Board) {
                let Some(s) = has(i) else { continue };
                let block = matches!(s.name(), "mangrove_roots" | "pumpkin" | "melon" | "slime_block" | "honeycomb_block");
                let tilt = ((p.x * 31 + p.z * 17 + p.y + i as i32) % 7 - 3) as f32 * 1.5;
                let t = if block { rx(90.0) * size(0.5) * shift(0.0, 0.4375, 0.0) } else { rz(tilt) };
                g.item(s, fixed, m * t, light);
                m *= shift(0.0, 0.0, if block { 0.5 } else { 0.0625 });
            }
        }
        // 浴缸的水存在头那一半，那一半连尾巴的水面一起画
        K::Tank | K::Toilet if h.amount > 0 => {
            fluid(g, art, h, id, base, light);
            if reg().is(id, "type", "head")
                && let Some(d) = shape::half(id)
            {
                fluid(g, art, h, reg().with(id, "type", "bottom"), base * Mat4::from_translation(vec(d).as_vec3()), light);
            }
        }
        K::Tv if on(id, "powered") => {
            let m = base * shift(0.5, 0.0, 0.5) * ry(-90.0 * quarter(f)) * shift(-0.5, 0.0, -0.345);
            let (x0, x1, y0, y1) = (0.246875, 0.753125, 0.184375, 0.628125);
            g.face(&WorldQuad {
                corners: [[x1, y1], [x1, y0], [x0, y0], [x0, y1]].map(|[x, y]| m.transform_point3(Vec3::new(x, y, 0.0))),
                uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
                texture: Some(art.channels[h.channel as usize % CHANNELS.len()]),
                color: [1.0; 4],
                light: None,
                translucent: false,
            });
        }
        K::Mat if h.image.len() == MAT_W * MAT_H => {
            let m = base * shift(0.5, 0.0, 0.5) * ry(180.0 - 90.0 * quarter(f)) * shift(-0.4375, 0.063, -0.3125) * size(0.0625);
            picture(g, &h.image, &m, light);
        }
        K::Fan => {
            let n = reg().block(id).name;
            let Some(b) = n.strip_prefix(NS).and_then(|n| art.blades.iter().find(|b| b.0 == n)) else { return };
            let m = base * shift(0.5, 0.5, 0.5) * aim(f) * ry(rig.lock().turn(p, pt)) * shift(-0.5, -0.5, -0.5);
            g.standalone(b.1, m, light);
        }
        _ => {}
    }
}

/// 要画东西的方块实体类型。
const DRAWN: [&str; 11] = ["plate", "storage_jar", "frying_pan", "grill", "toaster", "cutting_board", "sink", "toilet", "television", "door_mat", "ceiling_fan"];

pub fn register(r: &mut Registrar, rig: &SharedRig) {
    let art = Arc::new(Art {
        channels: CHANNELS.iter().map(|c| r.register_world_texture(&format!("{NS}tv_channels/{}", c.0))).collect(),
        water: r.register_world_texture("block/water_still"),
        lava: r.register_world_texture("block/lava_still"),
        blades: TABLE
            .blocks
            .iter()
            .filter(|b| b.is("CeilingFanBlock"))
            .map(|b| (b.name.as_str(), r.register_standalone_model(&format!("{NS}extra/{}_blade", b.name))))
            .collect(),
    });
    for name in DRAWN {
        let (art, rig) = (art.clone(), rig.clone());
        r.register_block_entity_renderer(&format!("{NS}{name}"), move |g, c| emit(g, &art, &rig, c));
    }
}
