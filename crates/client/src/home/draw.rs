//! 画在家具上的东西：盘子里、锅里、砧板上的食物，罐子里装的，水槽里的水，电视画面，门垫的画，吊扇的叶片。

use gfx::EntityVertex;
use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::furniture::{CHANNELS, MAT_COLORS, MAT_H, MAT_W, front, kitchen, water};
use sim::item::Stack;
use sim::furniture::power::Homes;
use sim::level::{BlockEntity, Kind as K, kind};
use sim::place::{DOWN, E, N, S, UP, W, facing_of, vec};
use world::BlockId;
use world::blocks::reg;
use world::visual::{Display, visuals};

use super::{FLUSH, Rig};
use crate::blockitem::{self, Solid, Verts};
use crate::replica::block_entity::BlockEntities;

/// 要烘焙进贴图数组的：电视频道、发电机范围的墙。
pub fn textures() -> Vec<String> {
    CHANNELS.iter().map(|c| format!("furniture/tv_channels/{}", c.0)).chain(["powerable_area", "unpowerable_area"].map(|n| format!("furniture/misc/{n}"))).collect()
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

/// 一个物品：m 里先走完摆法，再画模型。
fn item(out: &mut Verts, s: &Stack, m: Mat4, place: Option<fn(&world::visual::ItemLook) -> &Display>, light: [f32; 2]) {
    if crate::modmodels::is_solid(s.id) {
        let at = m * if place.is_some() { crate::modmodels::display(s, modapi::client::render::ItemDisplayContext::Fixed) } else { shift(-0.5, -0.5, -0.5) };
        out.solids.push(Solid { stack: *s, at, light });
        return;
    }
    let Some(look) = visuals().item(s.id) else { return };
    let m = m * place.map_or_else(|| shift(-0.5, -0.5, -0.5), |f| blockitem::display(f(look), false));
    blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
}

const FIXED: Option<fn(&world::visual::ItemLook) -> &Display> = Some(|l| &l.fixed);

/// 四个角一块面，颜色是 sRGB 数值。
pub fn quad(out: &mut Vec<EntityVertex>, p: [Vec3; 4], uv: [[f32; 2]; 4], color: [f32; 4], light: [f32; 2], info: [u32; 4]) {
    let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y).to_array();
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(EntityVertex { pos: p[i].to_array(), uv: uv[i], normal: n, color, light, info });
    }
}

/// 平底锅、烤架上的：平躺着，翻面时抛起来转一圈半。
fn food(out: &mut Verts, s: &Stack, base: Mat4, at: [f32; 3], rot: u8, flip: Option<f32>, flipped: bool, k: f32, light: [f32; 2]) {
    let t = flip.unwrap_or(0.0);
    let up = if t <= 0.5 { 1.0 - (1.0 - t / 0.5).powi(4) } else { 1.0 - ((t - 0.5) / 0.5).powi(4) };
    let over = if flip.is_none() && flipped { 180.0 } else { -540.0 * t };
    let m = base * shift(at[0], at[1] + up * 0.75, at[2]) * rx(90.0) * rz(90.0 * rot as f32) * rx(over) * size(k);
    item(out, s, m, FIXED, light);
}

fn rgb(c: u32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]
}

/// 门垫的画：同一行颜色一样的连成一条。m = 门垫平面（x 向右 0..14，z 向下 0..10）→ 相对相机。
pub fn picture(out: &mut Vec<EntityVertex>, image: &[u8], m: &Mat4, light: [f32; 2], info: [u32; 4]) {
    for y in 0..MAT_H {
        let row = &image[y * MAT_W..(y + 1) * MAT_W];
        let mut x = 0;
        for run in row.chunk_by(|a, b| a == b) {
            let (a, b) = (x as f32, (x + run.len()) as f32);
            x += run.len();
            if run[0] != 0 {
                let p = [[a, y as f32], [a, y as f32 + 1.0], [b, y as f32 + 1.0], [b, y as f32]].map(|[x, z]| m.transform_point3(Vec3::new(x, 0.0, z)));
                quad(out, p, [[0.0; 2]; 4], rgb(MAT_COLORS[run[0] as usize & 15]), light, info);
            }
        }
    }
}

/// 一件家具。base = 方块角 → 相对相机。
pub fn emit(out: &mut Verts, seen: &BlockEntities, rig: &Rig, p: IVec3, id: BlockId, be: &BlockEntity, base: Mat4, light: [f32; 2], pt: f32) {
    let Some(h) = be.home.as_deref() else { return };
    let f = facing_of(id);
    let has = |i: usize| be.items.get(i).and_then(|s| s.as_ref());
    match kind(id) {
        K::Dish => {
            if let Some(s) = has(0) {
                item(out, s, base * shift(0.5, 0.046875, 0.5) * aim(way(h.rot)) * size(0.499), FIXED, light);
            }
        }
        K::Jar => {
            let mut m = base * shift(0.5, 0.015625, 0.5) * size(0.499);
            for i in 0..be.items.len() {
                if let Some(s) = has(i) {
                    item(out, s, m * aim(f) * ry(180.0), None, light);
                }
                m = m * shift(0.0, 0.0625, 0.0) * ry(90.0 / 2.01);
            }
        }
        K::Pan => {
            if let Some(s) = has(0) {
                food(out, s, base, [0.5, 0.140625, 0.5], h.rot, rig.flipping(p, 0, pt), h.flipped, 0.4375, light);
            }
        }
        K::Grill => {
            for (i, c) in h.cook.iter().enumerate() {
                if let Some(s) = has(kitchen::COALS + i) {
                    let at = (kitchen::spot(p, i) - p.as_dvec3()).as_vec3().to_array();
                    food(out, s, base, at, c.rot, rig.flipping(p, i as u8, pt), c.flipped, 0.375, light);
                }
            }
            for i in 0..kitchen::COALS {
                if let Some(s) = has(i) {
                    let m = base * shift(0.3 + 0.2 * (i % 3) as f32, 0.85, 0.3 + 0.2 * (i / 3) as f32) * rx(90.0) * ry(10.0) * rz(10.0) * rx(5.0) * size(0.375);
                    item(out, s, m, FIXED, light);
                }
            }
        }
        K::Toaster => {
            let n = vec(f).as_vec3() * 0.095;
            let y = if reg().is(id, "powered", "true") { 0.375 } else { 0.4375 };
            for (i, k) in [(0, 1.0), (1, -1.0)] {
                if let Some(s) = has(i) {
                    item(out, s, base * shift(0.5 + n.x * k, y, 0.5 + n.z * k) * aim(f) * rx(90.0) * size(0.5), FIXED, light);
                }
            }
        }
        K::Board => {
            let mut m = base * shift(0.5, 0.078125, 0.5) * aim(f) * ry(180.0) * size(0.5);
            for i in 0..be.items.len() {
                let Some(s) = has(i) else { continue };
                let block = matches!(s.name(), "mangrove_roots" | "pumpkin" | "melon" | "slime_block" | "honeycomb_block");
                let tilt = ((p.x * 31 + p.z * 17 + p.y + i as i32) % 7 - 3) as f32 * 1.5;
                let t = if block { rx(90.0) * size(0.5) * shift(0.0, 0.4375, 0.0) } else { rz(tilt) };
                item(out, s, m * t, FIXED, light);
                m *= shift(0.0, 0.0, if block { 0.5 } else { 0.0625 });
            }
        }
        K::Tank | K::Toilet => {
            let h = seen.home_at(water::tank_at(p, id));
            if h.amount == 0 {
                return;
            }
            let [x0, y0, z0, x1, y1, z1] = water::surface(id);
            let y = y0 + (y1 - y0) * (h.amount as f32 / water::capacity(id) as f32).min(1.0);
            let lava = h.fluid == water::LAVA;
            let Some(&(layer, _)) = crate::entities::SPRITES.get().and_then(|s| s.get(if lava { "block/lava_still" } else { "block/water_still" })) else { return };
            let c = [[x0, z0], [x0, z1], [x1, z1], [x1, z0]];
            let p = c.map(|[x, z]| base.transform_point3(Vec3::new(x, y, z)));
            let [tex, layer] = blockitem::tex_info(layer);
            if lava {
                quad(&mut out.solid, p, c, [1.0; 4], [1.0, 1.0], [tex, layer, 3, 0]);
            } else {
                quad(&mut out.glass, p, c, rgb(0x3F76E4), light, [tex, layer, 3, 0]);
            }
        }
        K::Tv => {
            if !reg().is(id, "powered", "true") {
                return;
            }
            let name = CHANNELS[h.channel as usize % CHANNELS.len()].0;
            let Some(&(layer, _)) = crate::entities::SPRITES.get().and_then(|s| s.get(&format!("furniture/tv_channels/{name}"))) else { return };
            debug_assert_eq!(front(id), world::blocks::opposite(f));
            let m = base * shift(0.5, 0.0, 0.5) * ry(-90.0 * quarter(f)) * shift(-0.5, 0.0, -0.345);
            let (x0, x1, y0, y1) = (0.246875, 0.753125, 0.184375, 0.628125);
            let q = [[x1, y1], [x1, y0], [x0, y0], [x0, y1]].map(|[x, y]| m.transform_point3(Vec3::new(x, y, 0.0)));
            let [tex, layer] = blockitem::tex_info(layer);
            quad(&mut out.solid, q, [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], [1.0; 4], [1.0, 1.0], [tex, layer, 2, 0]);
        }
        K::Mat if !h.image.is_empty() => {
            let m = base * shift(0.5, 0.0, 0.5) * ry(180.0 - 90.0 * quarter(f)) * shift(-0.4375, 0.063, -0.3125) * size(0.0625);
            picture(&mut out.solid, &h.image, &m, light, [4, 0, 3, 0]);
        }
        K::Fan => {
            let n = reg().block(id).name;
            let i = world::furniture::WOODS.iter().position(|w| n.strip_prefix(w).is_some_and(|r| r.starts_with("_light") || r.starts_with("_dark_ceil"))).unwrap_or(0) * 2 + n.ends_with("_dark_ceiling_fan") as usize;
            let Some(look) = visuals().alts.get(world::visual::FURNITURE + i) else { return };
            let t = rig.fans.get(&p).map_or(0.0, |b| b.last + (b.turn - b.last) * pt);
            let m = base * shift(0.5, 0.5, 0.5) * aim(f) * ry(t) * shift(-0.5, -0.5, -0.5);
            let from = out.solid.len();
            blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
            out.solid[from..].iter_mut().for_each(|v| v.info[2] = 3);
        }
        _ => {}
    }
}

/// 马桶里正在冲走的东西：转着往下沉。
pub fn flushed(out: &mut Verts, rig: &Rig, cam: DVec3, pt: f32, light: impl Fn(DVec3) -> [f32; 2]) {
    for f in &rig.flushed {
        let t = (f.age as f32 + pt) / FLUSH as f32;
        let m = Mat4::from_translation((f.pos - cam).as_vec3() - Vec3::Y * (0.35 * t - 0.1)) * ry(t * t * 1080.0);
        item(out, &f.stack, m, Some(|l| &l.ground), light(f.pos));
    }
}
