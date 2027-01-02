//! 用原版盒子模型画的小东西：鞘翅、盔甲架、拴绳和绳结、蜜蜂、鞍；还有展示框、地图。

use gfx::EntityVertex;
use glam::{DVec3, EulerRot, IVec3, Mat4, Quat, Vec3};
use sim::level::Level;
use sim::map::MarkKind;
use sim::mob::{Kind, Mob, Tie, flag, leash};
use sim::player::Player;
use sim::things::{CHEST, Frame, HEAD, Stand};
use world::visual::{COMPASS, FRAMES, visuals};

use crate::blockitem::{self, Verts, tex_info};
use crate::gui::{Gui, atlas::Rect};
use crate::player_model::{Cube, PartPose, emit_cube};
use crate::replica::maps::Pictures;
use modapi::client::MapData;

/// 地图标记的种类，见 [`MarkKind`]。
pub const PLAYER: u32 = MarkKind::Player as u32;
pub const OFF_MAP: u32 = MarkKind::PlayerOffMap as u32;
pub const FRAME: u32 = MarkKind::Frame as u32;

/// 展示框里的小东西、盔甲架、蜜蜂画到多远；地图墙看得远一些。
const FAR: f64 = 64.0;
const MAP_FAR: f64 = 128.0;

/// 要烘焙进贴图数组的模型贴图（都放进 64×64 的大图）。
pub fn textures() -> Vec<String> {
    [
        // 着了火的生物（mobs.rs 的 flames）
        "block/fire_0",
        "block/fire_1",
        "entity/equipment/wings/elytra",
        "entity/armorstand/armorstand",
        "entity/lead_knot/lead_knot",
        "entity/experience/experience_orb",
        "misc/shadow",
        "entity/equipment/pig_saddle/saddle",
        "entity/bee/bee",
        "entity/bee/bee_angry",
        "entity/bee/bee_nectar",
        "entity/bee/bee_angry_nectar",
        "entity/bee/bee_baby",
        "entity/bee/bee_angry_baby",
        "entity/bee/bee_nectar_baby",
        "entity/bee/bee_angry_nectar_baby",
        "map/map_background",
        "map/map_background_checkerboard",
    ]
    .iter()
    .chain(&MARKS)
    .map(|s| s.to_string())
    .collect()
}

/// 每种标记的贴图，次序同 [`MarkKind`]（`MapDecorationType.assetId`）。
const MARKS: [&str; 40] = [
    "map/decorations/player",
    "map/decorations/frame",
    "map/decorations/red_marker",
    "map/decorations/blue_marker",
    "map/decorations/target_x",
    "map/decorations/target_point",
    "map/decorations/player_off_map",
    "map/decorations/player_off_limits",
    "map/decorations/woodland_mansion",
    "map/decorations/ocean_monument",
    "map/decorations/white_banner",
    "map/decorations/orange_banner",
    "map/decorations/magenta_banner",
    "map/decorations/light_blue_banner",
    "map/decorations/yellow_banner",
    "map/decorations/lime_banner",
    "map/decorations/pink_banner",
    "map/decorations/gray_banner",
    "map/decorations/light_gray_banner",
    "map/decorations/cyan_banner",
    "map/decorations/purple_banner",
    "map/decorations/blue_banner",
    "map/decorations/brown_banner",
    "map/decorations/green_banner",
    "map/decorations/red_banner",
    "map/decorations/black_banner",
    "map/decorations/red_x",
    "map/decorations/desert_village",
    "map/decorations/plains_village",
    "map/decorations/savanna_village",
    "map/decorations/snowy_village",
    "map/decorations/taiga_village",
    "map/decorations/jungle_temple",
    "map/decorations/swamp_hut",
    "map/decorations/trial_chambers",
    "map/decorations/abandoned_camp",
    "map/decorations/ancient_city",
    "map/decorations/desert_pyramid",
    "map/decorations/mineshaft",
    "map/decorations/warm_ocean_ruins",
];

/// 挂在展示框里不画的（`MapDecorationType.showOnItemFrame` 是假）。
const HAND_ONLY: [u32; 5] =
    [MarkKind::Player as u32, MarkKind::RedMarker as u32, MarkKind::BlueMarker as u32, MarkKind::PlayerOffMap as u32, MarkKind::PlayerOffLimits as u32];

pub fn orb_icon(value: i32) -> usize {
    [3, 7, 17, 37, 73, 149, 307, 617, 1237, 2477].partition_point(|&n| n <= value)
}

pub fn orb_color(age: f32) -> [u8; 4] {
    let phase = age * 0.5;
    let red = (phase.sin() + 1.0) * 0.5 * 255.0;
    let blue = ((phase + std::f32::consts::TAU * 2.0 / 3.0).sin() + 1.0) * 0.1 * 255.0;
    [red as u8, 255, blue as u8, 128]
}

/// 经验球和刚捡走的副本。颜色按客户端见到它以后过了几刻来算。
pub fn orbs(
    out: &mut Verts, game: &game::Game, replica: &crate::replica::Replica, copies: &[crate::fx::OrbCopy],
    eye: crate::people::Eye, block: impl Fn(IVec3) -> world::BlockId, light: impl Fn(i32, i32, i32) -> (u8, u8),
) {
    if game.lv.orbs.is_empty() && copies.is_empty() {
        return;
    }
    let Some(([array, layer], [w, h])) = sprite("entity/experience/experience_orb") else { return };
    let shadow = sprite("misc/shadow");
    let dark = game.lv.sky_darken();
    let pt = eye.pt;
    let mut emit = |o: &sim::orb::Orb, pos: DVec3| {
        let at = (pos - eye.pos).as_vec3();
        let dist = at.length_squared();
        if dist >= (FAR * FAR) as f32 {
            return;
        }
        if let Some((tex, size)) = shadow {
            let power = (1.0 - dist / 256.0) * 0.75;
            if power > 0.0 {
                orb_shadow(&mut out.glass, pos, eye.pos, power, tex, size, dark, &block, &light);
            }
        }
        let icon = orb_icon(o.value);
        let (u, v) = ((icon % 4) as f32 * w * 0.25, (icon / 4) as f32 * h * 0.25);
        let (r, b) = (u + w * 0.25, v + h * 0.25);
        let uv = [[u, b], [r, b], [r, v], [u, v]];
        let color = orb_color(o.age as f32 + pt).map(|c| c as f32 / 255.0);
        let corners = [(-0.5, -0.25), (0.5, -0.25), (0.5, 0.75), (-0.5, 0.75)];
        let p = corners.map(|(x, y)| at + Vec3::Y * 0.1 + eye.turn * Vec3::new(x, y, 0.0) * 0.3);
        let cell = (pos + DVec3::Y * 0.425).floor().as_ivec3();
        let (sky, lamp) = light(cell.x, cell.y, cell.z);
        let lit = [sky as f32 / 15.0, (lamp + 7).min(15) as f32 / 15.0];
        quad(&mut out.glass, p, uv, eye.turn * Vec3::Y, lit, color, [array, layer, 1, 0]);
    };
    for o in &game.lv.orbs {
        // 同线程单人时世界里的是服务端的球，闪烁仍从副本出现时算起。
        emit(replica.objects.orb(o.key).unwrap_or(o), o.old.lerp(o.pos, pt as f64));
    }
    for c in copies {
        let player = if c.by == replica.own.id() {
            &game.player
        } else if let Some(person) = replica.entities.people.list().iter().find(|p| p.id == c.by) {
            &person.player
        } else {
            continue;
        };
        let target = player.pos_at(pt as f64) + DVec3::Y * (player.eye_height_at(pt) as f64 / 2.0);
        emit(&c.orb, c.pos(target, pt));
    }
}

/// 26.3 EntityRenderer.extractShadowPiece。按格子裁剪，避免贴图数组在边沿重复采样。
#[allow(clippy::too_many_arguments)]
fn orb_shadow(
    out: &mut Vec<EntityVertex>, pos: DVec3, cam: DVec3, power: f32, tex: [u32; 2], size: [f32; 2],
    dark: u8, block: &impl Fn(IVec3) -> world::BlockId, light: &impl Fn(i32, i32, i32) -> (u8, u8),
) {
    const R: f64 = 0.15;
    let depth = (power as f64 * 2.0 - 1.0).min(R);
    let lo = (pos - DVec3::new(R, depth, R)).floor().as_ivec3();
    let hi = (pos + DVec3::new(R, 0.0, R)).floor().as_ivec3();
    for x in lo.x..=hi.x {
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                let below = block(IVec3::new(x, y - 1, z));
                if !matches!(sim::collide::solid_boxes(below), [b] if *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]) {
                    continue;
                }
                let (sky, lamp) = light(x, y, z);
                let raw = sky.saturating_sub(dark).max(lamp);
                if raw <= 3 {
                    continue;
                }
                let l = raw as f32 / 15.0;
                let alpha = (power - (pos.y - y as f64) as f32 * 0.5) * 0.5 * l / (4.0 - 3.0 * l);
                let (x0, x1) = ((x as f64 - pos.x).max(-R), (x as f64 + 1.0 - pos.x).min(R));
                let (z0, z1) = ((z as f64 - pos.z).max(-R), (z as f64 + 1.0 - pos.z).min(R));
                let corners = [(x0, z0), (x0, z1), (x1, z1), (x1, z0)];
                let uv = corners.map(|(x, z)| [(0.5 - x / (2.0 * R)) as f32 * size[0], (0.5 - z / (2.0 * R)) as f32 * size[1]]);
                let p = corners.map(|(x, z)| (DVec3::new(pos.x + x, y as f64 + 0.001, pos.z + z) - cam).as_vec3());
                quad(out, p, uv, Vec3::Y, [1.0; 2], [1.0, 1.0, 1.0, alpha.clamp(0.0, 1.0)], [tex[0], tex[1], 7, 0]);
            }
        }
    }
}

/// 一张贴图在哪个数组第几层、占左上角多大。
fn sprite(name: &str) -> Option<([u32; 2], [f32; 2])> {
    crate::entities::SPRITES.get()?.get(name).map(|s| (tex_info(s.0), s.1))
}

fn skin(name: &str) -> Option<[u32; 2]> {
    sprite(name).map(|s| s.0)
}

/// 一个部件的盒子，换成别的贴图（emit_cube 默认用玩家皮肤）。
fn cubes(out: &mut Vec<EntityVertex>, m: &Mat4, list: &[Cube], tex: [u32; 2], light: [f32; 2], color: [f32; 4]) {
    let start = out.len();
    for c in list {
        emit_cube(out, m, c);
    }
    for v in &mut out[start..] {
        (v.light, v.color, v.info) = (light, color, [tex[0], tex[1], 1, 0]);
    }
}

const fn cube(u: f32, v: f32, min: [f32; 3], size: [f32; 3], grow: f32) -> Cube {
    Cube { u, v, min, size, grow }
}

/// 左右镜像（贴图也跟着镜像）。
fn mirror() -> Mat4 {
    Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// 玩家背上的鞘翅（WingsLayer + ElytraModel）。root = 人物模型空间。
/// `own` 是玩家自己的鞘翅贴图（WingsLayer.getPlayerElytraTexture）。
pub fn wings(out: &mut Vec<EntityVertex>, root: &Mat4, p: &Player, pt: f32, light: [f32; 2], own: Option<crate::skins::Slot>) {
    let r = p.wing_o.lerp(p.wing, pt);
    elytra(out, root, r, if p.is_crouching_pose() { 3.0 } else { 0.0 }, light, own);
}

fn elytra(out: &mut Vec<EntityVertex>, root: &Mat4, r: Vec3, y: f32, light: [f32; 2], own: Option<crate::skins::Slot>) {
    // 皮肤大图是 0 号贴图
    let Some(tex) = own.map(|_| [0; 2]).or_else(|| skin("entity/equipment/wings/elytra")) else { return };
    let start = out.len();
    let m = *root * shift(0.0, 0.0, 0.125);
    let c = [cube(22.0, 0.0, [-10.0, 0.0, 0.0], [10.0, 20.0, 2.0], 1.0)];
    let left = PartPose { x: 5.0, y, z: 0.0, x_rot: r.x, y_rot: r.y, z_rot: r.z };
    let right = PartPose { x: -5.0, y_rot: -r.y, z_rot: -r.z, ..left };
    cubes(out, &(m * left.matrix()), &c, tex, light, [1.0; 4]);
    cubes(out, &(m * right.matrix() * mirror()), &c, tex, light, [1.0; 4]);
    if let Some(s) = own {
        // 皮肤采样不需要数组层号，借这一项保留换到大图前的模型纹素坐标。
        for v in &mut out[start..] {
            v.info[1] = (v.uv[0] * 64.0).round() as u32 | (((v.uv[1] * 64.0).round() as u32) << 16);
        }
        s.apply(&mut out[start..], 32.0);
    }
}

/// 四个角 + 贴图坐标，不打明暗。
fn quad(out: &mut Vec<EntityVertex>, p: [Vec3; 4], uv: [[f32; 2]; 4], n: Vec3, light: [f32; 2], color: [f32; 4], info: [u32; 4]) {
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(EntityVertex { pos: p[i].to_array(), uv: uv[i], normal: n.to_array(), color, light, info });
    }
}

// ---------------------------------------------------------------- 地图

/// 这种标记的贴图；不画是 None。`framed` = 图挂在展示框里（`MapDecorationType.showOnItemFrame`）。
pub fn mark_sprite(ty: u32, framed: bool) -> Option<&'static str> {
    MARKS.get(ty as usize).copied().filter(|_| !framed || !HAND_ONLY.contains(&ty))
}

/// 画过的地图在界面图集里占着的格子；不够时换掉最久没看的。
#[derive(Default)]
pub struct Maps {
    pool: Vec<(u32, u32, u64, Rect)>,
    clock: u64,
    /// 模组给的、拿在手上的那张画：物品、第几版、在哪。
    picture: Option<(world::BlockId, u64, Rect)>,
}

/// 同时最多留几张。
const POOL: usize = 48;

impl Maps {
    pub fn rect(&mut self, gui: &mut Gui, tag: u32, m: &dyn MapData) -> Option<Rect> {
        self.clock += 1;
        let paint = || m.pixels().iter().flat_map(|&p| sim::map::rgba(p)).collect::<Vec<u8>>();
        if let Some(s) = self.pool.iter_mut().find(|s| s.0 == tag) {
            s.2 = self.clock;
            // 正在画的那张改得勤，隔几帧传一次就够
            if s.1 != m.version() && self.clock % 4 == 0 {
                s.1 = m.version();
                gui.atlas.update(s.3, paint());
            }
            return Some(s.3);
        }
        let n = sim::map::SIZE as u32;
        if self.pool.len() < POOL {
            let r = gui.atlas.add_raw(n, n, paint());
            if r.w > 0 {
                self.pool.push((tag, m.version(), self.clock, r));
                return Some(r);
            }
        }
        let s = self.pool.iter_mut().min_by_key(|s| s.2)?;
        (s.0, s.1, s.2) = (tag, m.version(), self.clock);
        gui.atlas.update(s.3, paint());
        Some(s.3)
    }

    /// 模组给的、拿法和地图一样的画面（[`modapi::client::map_like`]）：版本变了才重画，满亮度。
    #[allow(clippy::too_many_arguments)]
    pub fn picture(&mut self, out: &mut Vec<EntityVertex>, gui: &mut Gui, item: &dyn modapi::client::map_like::MapLikeItem, stack: &sim::item::Stack, time: u64, m: Mat4, to_world: &Mat4) {
        let Some(p) = item.picture(stack, time) else { return };
        if self.picture.is_none_or(|(id, version, _)| (id, version) != (stack.id, p.version)) {
            let Some(img) = item.paint(stack, time, &|id| gui.read_image(id)) else { return };
            let r = match self.picture {
                Some((.., r)) if (r.w, r.h) == (img.width, img.height) => {
                    gui.atlas.update(r, img.pixels);
                    r
                }
                _ => gui.atlas.add_raw(img.width, img.height, img.pixels),
            };
            if r.w == 0 {
                return;
            }
            self.picture = Some((stack.id, p.version, r));
        }
        let Some((.., r)) = self.picture else { return };
        let normal = to_world.transform_vector3(m.transform_vector3(Vec3::NEG_Z)).normalize_or_zero();
        let m = m * p.pose;
        let [x0, y0, x1, y1] = p.rect;
        let [k, kv] = gfx::ATLAS.map(|n| 1.0 / n as f32);
        let (u0, v0, u1, v1) = (r.x as f32 * k, r.y as f32 * kv, (r.x + r.w) as f32 * k, (r.y + r.h) as f32 * kv);
        let at = |x: f32, y: f32| m.transform_point3(Vec3::new(x, y, 0.0));
        quad(out, [at(x0, y1), at(x1, y1), at(x1, y0), at(x0, y0)], [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], normal, [1.0, 1.0], [1.0; 4], [3, 0, 2, 1]);
    }

    /// 换世界：编号又从头来了。
    pub fn forget(&mut self) {
        if let Some(p) = &mut self.picture {
            p.0 = world::AIR;
        }
        for s in &mut self.pool {
            (s.0, s.2) = (u32::MAX, 0);
        }
    }

    /// 画一张地图（MapRenderer）：m = 图的空间（0..128，y 向下，z 朝里）。hand = 1 是拿在手里的，0 是展示框里的（只画展示框的标记）。
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, verts: &mut Verts, gui: &mut Gui, seen: &Pictures, tag: u32, m: &Mat4, normal: Vec3, light: [f32; 2], hand: u32) {
        let out = &mut verts.solid;
        let Some(map) = seen.get(tag) else { return };
        let Some(r) = self.rect(gui, tag, map) else { return };
        let [k, kv] = gfx::ATLAS.map(|n| 1.0 / n as f32);
        let at = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z));
        let (u0, v0, u1, v1) = (r.x as f32 * k, r.y as f32 * kv, (r.x + r.w) as f32 * k, (r.y + r.h) as f32 * kv);
        quad(out, [at(0.0, 128.0, -0.01), at(128.0, 128.0, -0.01), at(128.0, 0.0, -0.01), at(0.0, 0.0, -0.01)], [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], normal, light, [1.0; 4], [3, 0, 2, hand]);
        // 原版一个标记往前 0.001、名字全在 -0.025；这里深度没那么细，隔 0.1，多了就挤在一起，总共不超过 1
        let step = 0.1f32.min(1.0 / map.marks.len().max(1) as f32);
        let mut z = -0.12;
        let mut mark = |name: &str, [x, y]: [f32; 2], turn: u32| {
            let Some((tex, s)) = sprite(name) else { return };
            let d = *m * shift(x + 64.0, y + 64.0, z) * Mat4::from_rotation_z(turn as f32 * std::f32::consts::TAU / 16.0) * Mat4::from_scale(Vec3::splat(4.0)) * shift(-0.125, 0.125, 0.0);
            z -= step;
            let p = [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(x, y)| d.transform_point3(Vec3::new(x, y, 0.0)));
            quad(out, p, [[0.0, 0.0], [s[0], 0.0], s, [0.0, s[1]]], normal, light, [1.0; 4], [tex[0], tex[1], 2, hand]);
        };
        for d in &map.marks {
            let Some(name) = mark_sprite(d.ty, hand == 0) else { continue };
            mark(name, [d.x, d.y].map(|v| v as f32 / 2.0), d.rot as u32);
        }
        // 名字在标记下面居中，半透明的黑底；一律叠在全部标记前面（`submitNodeCollector.order(1)`）
        z -= 0.1;
        for d in map.marks.iter().filter(|d| mark_sprite(d.ty, hand == 0).is_some()) {
            let Some(name) = &d.name else { continue };
            let name = crate::multiplayer::text(name, &|k| gui.tr(k));
            let w = gui.text_width(&name);
            if w <= 0.0 {
                continue;
            }
            let s = (25.0 / w).clamp(0.0, 6.0 / 9.0);
            let at = *m * shift(d.x as f32 / 2.0 + 64.0 - w * s / 2.0, d.y as f32 / 2.0 + 68.0, z) * Mat4::from_scale(Vec3::new(s, s, 1.0));
            let p = [(-1.0, 9.0), (w, 9.0), (w, -1.0), (-1.0, -1.0)].map(|(x, y)| at.transform_point3(Vec3::new(x, y, 0.0)));
            quad(&mut verts.glass, p, [[0.0; 2]; 4], normal, light, [0.0, 0.0, 0.0, 128.0 / 255.0], [4, 0, 2, hand]);
            let mut cv = crate::gui::canvas::Canvas::new(1.0, gui.atlas.white);
            gui.text(&mut cv, &name, 0.0, 0.0, 0xFFFF_FFFF, false);
            verts.solid.extend(cv.verts.iter().map(|v| EntityVertex {
                pos: at.transform_point3(Vec3::new(v.pos[0], v.pos[1], -step / 2.0)).to_array(),
                uv: [v.uv[0] * k, v.uv[1] * kv],
                normal: normal.to_array(),
                color: v.color,
                light,
                info: [3, 0, 2, hand],
            }));
            z -= step;
        }
    }

    /// 拿在手里的地图（renderMap）。m = 手里的位置；to_world 把相机空间的法线转回世界。
    #[allow(clippy::too_many_arguments)]
    pub fn in_hand(&mut self, out: &mut Verts, gui: &mut Gui, seen: &Pictures, tag: u32, m: Mat4, to_world: &Mat4, light: [f32; 2]) {
        let m = m
            * Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_rotation_z(std::f32::consts::PI)
            * Mat4::from_scale(Vec3::splat(0.38))
            * shift(-0.5, -0.5, 0.0)
            * Mat4::from_scale(Vec3::splat(1.0 / 128.0));
        let n = to_world.transform_vector3(m.transform_vector3(Vec3::NEG_Z)).normalize_or_zero();
        let known = seen.get(tag).is_some();
        if let Some((tex, s)) = sprite(if known { "map/map_background_checkerboard" } else { "map/map_background" }) {
            let c = [(-7.0, 135.0), (135.0, 135.0), (135.0, -7.0), (-7.0, -7.0)].map(|(x, y)| m.transform_point3(Vec3::new(x, y, 0.0)));
            quad(&mut out.solid, c, [[0.0, s[1]], s, [s[0], 0.0], [0.0, 0.0]], n, light, [1.0; 4], [tex[0], tex[1], 2, 1]);
        }
        // 手的深度压扁过，叠着的几层要离开一点
        self.draw(out, gui, seen, tag, &(m * Mat4::from_scale(Vec3::new(1.0, 1.0, 8.0))), n, light, 1);
    }
}

/// Direction.toYRot（我们的方向编号）。
fn face_yaw(dir: usize) -> f32 {
    [270.0, 90.0, 0.0, 0.0, 0.0, 180.0][dir]
}

/// 指南针指哪一帧（0..32）：从 from 看，yaw 朝着的方向是指针的正上方。
pub fn compass(from: DVec3, yaw: f32, to: DVec3) -> f32 {
    let d = to - from;
    let aim = if d.x * d.x + d.z * d.z < 1e-5 { 0.0 } else { (d.z.atan2(d.x) / std::f64::consts::TAU) as f32 };
    (0.5 - (yaw / 360.0 - 0.25 - aim)).rem_euclid(1.0)
}

pub fn compass_frame(turn: f32) -> u32 {
    ((turn * 32.0).round() as u32 + 16) % 32
}

// ---------------------------------------------------------------- 世界里的东西

/// 画这一帧的东西要知道的。
pub struct Scene<'a> {
    pub cam: DVec3,
    /// 相机朝哪。
    pub forward: Vec3,
    pub pt: f32,
    pub lv: &'a Level,
    pub entities: &'a crate::replica::entity::Entities,
    pub maps: &'a Pictures,
    pub player: &'a Player,
    pub first_person: bool,
    /// 指南针指哪。
    pub home: DVec3,
}

impl Scene<'_> {
    /// 离得近、不在背后。
    fn sees(&self, p: DVec3, far: f64) -> bool {
        let d = p - self.cam;
        d.length_squared() < far * far && d.as_vec3().dot(self.forward) > -3.0
    }

    /// 一个实体模型的根（LivingEntityRenderer）：脚底在 p、身体朝 yaw、侧倒 roll 度。
    fn root(&self, p: DVec3, yaw: f32, roll: f32) -> Mat4 {
        Mat4::from_translation((p - self.cam).as_vec3())
            * Mat4::from_rotation_y((180.0 - yaw).to_radians())
            * Mat4::from_rotation_z(roll.to_radians())
            * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
            * shift(0.0, -1.501, 0.0)
    }

    /// 绳子在人手里的那头（Player.getRopeHoldPosition）。
    fn grip(&self) -> DVec3 {
        let p = self.player;
        let at = p.pos_at(self.pt as f64);
        let rot = |v: Vec3, pitch: f32, yaw: f32| Quat::from_euler(EulerRot::YXZ, -yaw.to_radians(), pitch.to_radians(), 0.0) * v;
        // 牵在主手里
        let side = if p.left_handed { 1.0 } else { -1.0 };
        if self.first_person {
            return at + DVec3::Y * p.eye_height_at(self.pt) as f64 + rot(Vec3::new(0.39 * side, -0.6, 0.3), p.x_rot, p.y_rot).as_dvec3();
        }
        let y = p.bbox().max.y - p.bbox().min.y - 1.0;
        at + rot(Vec3::new(0.22 * side, y.max(0.2) as f32, if p.is_crouching_pose() { -0.2 } else { 0.07 }), 0.0, p.y_body_rot).as_dvec3()
    }

    pub fn emit(&self, out: &mut Verts, gui: &mut Gui, maps: &mut Maps, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
        let l = |p: DVec3| {
            let (s, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
            [s as f32 / 15.0, b as f32 / 15.0]
        };
        for f in &self.lv.frames {
            let c = f.pos.as_dvec3() + 0.5;
            if self.sees(c, if f.map().is_some() { MAP_FAR } else { FAR }) {
                self.frame(out, gui, maps, f, l(c));
            }
        }
        for s in &self.lv.stands {
            if self.sees(s.pos, FAR) {
                self.stand(out, s, l(s.pos + DVec3::Y));
            }
        }
        let mut posts = Vec::new();
        for m in self.entities.mobs() {
            if !self.sees(m.pos, f64::INFINITY) || !crate::drawopts::sees_box(&m.bbox(), m.pos.distance_squared(self.cam)) {
                continue;
            }
            let p = m.at(self.pt as f64);
            let yaw = m.yaw_o + (m.yaw - m.yaw_o + 180.0).rem_euclid(360.0) * self.pt - 180.0 * self.pt;
            if m.kind == Kind::Bee {
                self.bee(&mut out.solid, m, p, yaw, l(p + DVec3::Y * 0.3));
            }
            if m.has(flag::SADDLE)
                && m.kind == Kind::Pig
                && let Some(tex) = skin("entity/equipment/pig_saddle/saddle")
            {
                let body = PartPose { y: 11.0, z: 2.0, x_rot: std::f32::consts::FRAC_PI_2, ..Default::default() };
                let m = self.root(p, yaw, roll(m, self.pt)) * body.matrix();
                cubes(&mut out.solid, &m, &[cube(28.0, 8.0, [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0], 0.5)], tex, l(p + DVec3::Y * 0.5), [1.0; 4]);
            }
            let Some(tie) = m.leash.filter(|_| m.alive()) else { continue };
            let to = match tie {
                Tie::Hand(_) => self.grip(),
                Tie::Post(k) => {
                    if !posts.contains(&k) {
                        posts.push(k);
                    }
                    leash::knot(k) + DVec3::Y * 0.2
                }
                Tie::Mob(id) => match self.entities.mob(id) {
                    Some(o) => o.at(self.pt as f64) + o.collar(o.yaw),
                    None => continue,
                },
            };
            let from = p + m.collar(yaw);
            self.rope(&mut out.solid, from, to, l(from), l(to));
        }
        for k in posts {
            let Some(tex) = skin("entity/lead_knot/lead_knot") else { break };
            let p = leash::knot(k);
            let m = Mat4::from_translation((p - self.cam).as_vec3()) * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
            cubes(&mut out.solid, &m, &[cube(0.0, 0.0, [-3.0, -8.0, -3.0], [6.0, 8.0, 6.0], 0.0)], tex, l(p), [1.0; 4]);
        }
    }

    /// ItemFrameRenderer。
    fn frame(&self, out: &mut Verts, gui: &mut Gui, maps: &mut Maps, f: &Frame, mut light: [f32; 2]) {
        if f.glow {
            light[1] = light[1].max(5.0 / 15.0);
        }
        let (x_rot, y_rot) = if f.dir / 2 == 1 { (if f.dir == sim::place::UP { -90.0f32 } else { 90.0 }, 180.0) } else { (0.0, 180.0 - face_yaw(f.dir)) };
        let m = Mat4::from_translation((f.pos.as_dvec3() + 0.5 - self.cam).as_vec3()) * Mat4::from_rotation_x(x_rot.to_radians()) * Mat4::from_rotation_y(y_rot.to_radians());
        let map = f.map();
        if let Some(look) = visuals().alts.get(FRAMES + f.glow as usize * 2 + map.is_some() as usize) {
            blockitem::emit(out, look, &(m * shift(-0.5, -0.5, -0.5)), &Mat4::IDENTITY, light, false);
        }
        let Some(item) = f.item.clone() else { return };
        let lit = if f.glow { [light[0], 1.0] } else { light };
        let m = m * shift(0.0, 0.0, 0.4375);
        if let Some(tag) = map {
            let m = m * Mat4::from_rotation_z((f.rot % 4) as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::PI) * Mat4::from_scale(Vec3::splat(1.0 / 128.0)) * shift(-64.0, -64.0, -1.0);
            maps.draw(out, gui, self.maps, tag, &m, sim::place::vec(f.dir).as_vec3(), lit, 0);
            return;
        }
        if crate::iedyn::frame_blueprint(out, item.clone(), f.rot, m, lit, (f.pos.as_dvec3() + 0.5).distance_squared(self.cam)) {
            return;
        }
        if crate::iedyn::frame_survey(out, gui, item.clone(), f.rot, m, lit, (f.pos.as_dvec3() + 0.5).distance_squared(self.cam)) {
            return;
        }
        if crate::modmodels::is_solid(item.id) {
            let at = m * Mat4::from_rotation_z((f.rot as f32 * 45.0).to_radians()) * Mat4::from_scale(Vec3::splat(0.5)) * crate::modmodels::display(&item, modapi::client::render::ItemDisplayContext::Fixed);
            out.solids.push(blockitem::Solid { stack: item, at, light: lit });
            return;
        }
        let look = if item.name() == "compass" {
            // 挂在墙上的指南针：指针按框的朝向和转的角度算
            let step = if f.dir / 2 == 1 { if f.dir == sim::place::UP { 90.0 } else { -90.0 } } else { 0.0 };
            let yaw = 180.0 + face_yaw(f.dir) + f.rot as f32 * 45.0 + step;
            visuals().alts.get(COMPASS + compass_frame(compass(f.pos.as_dvec3() + 0.5, yaw, self.home)) as usize)
        } else {
            blockitem::paint_stack(&item, false, blockitem::At::Gui).map(|p| p.look)
        };
        let Some(look) = look else { return };
        let m = m * Mat4::from_rotation_z((f.rot as f32 * 45.0).to_radians()) * Mat4::from_scale(Vec3::splat(0.5)) * blockitem::display(&look.fixed, false);
        match blockitem::paint_stack(&item, false, blockitem::At::Gui).filter(|p| p.colors.is_some() || !p.own.is_empty()) {
            Some(p) => blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, lit, false),
            None => blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false),
        }
    }

    /// ArmorStandRenderer + ArmorStandModel（没有手臂）。
    pub(crate) fn stand(&self, out: &mut Verts, s: &Stand, light: [f32; 2]) {
        let Some(tex) = skin("entity/armorstand/armorstand") else { return };
        let since = self.lv.time as f32 - s.hit as f32 + self.pt;
        let wiggle = if s.hit > 0 && since < 5.0 { (since / 1.5 * std::f32::consts::PI).sin() * 3.0 } else { 0.0 };
        let root = self.root(s.old.lerp(s.pos, self.pt as f64), s.yaw - wiggle, 0.0);
        let all = &mut out.solid;
        let head = root * PartPose::offset(0.0, 1.0, 0.0).matrix();
        let mut part = |m: Mat4, c: Cube| cubes(all, &m, &[c], tex, light, [1.0; 4]);
        part(head, cube(0.0, 0.0, [-1.0, -7.0, -1.0], [2.0, 7.0, 2.0], 0.0));
        part(root, cube(0.0, 26.0, [-6.0, 0.0, -1.5], [12.0, 3.0, 3.0], 0.0));
        part(root, cube(16.0, 0.0, [-3.0, 3.0, -1.0], [2.0, 7.0, 2.0], 0.0));
        part(root, cube(48.0, 16.0, [1.0, 3.0, -1.0], [2.0, 7.0, 2.0], 0.0));
        part(root, cube(0.0, 48.0, [-4.0, 10.0, -1.0], [8.0, 2.0, 2.0], 0.0));
        let one = 1f32.to_radians();
        part(root * PartPose { x: -1.9, y: 12.0, x_rot: one, z_rot: one, ..Default::default() }.matrix(), cube(8.0, 0.0, [-1.0, 0.0, -1.0], [2.0, 11.0, 2.0], 0.0));
        part(root * PartPose { x: 1.9, y: 12.0, x_rot: -one, z_rot: -one, ..Default::default() }.matrix() * mirror(), cube(40.0, 16.0, [-1.0, 0.0, -1.0], [2.0, 11.0, 2.0], 0.0));
        part(root * PartPose { y: 12.0, y_rot: -s.yaw.to_radians(), ..Default::default() }.matrix(), cube(0.0, 32.0, [-6.0, 11.0, -6.0], [12.0, 1.0, 12.0], 0.0));
        if s.gear[CHEST].clone().is_some_and(|g| g.name() == "elytra") {
            let first = all.len();
            elytra(all, &root, Vec3::new(0.261_799_4, 0.0, -0.261_799_4), 0.0, light, None);
            if s.gear[CHEST].as_ref().is_some_and(sim::item::Stack::has_foil) {
                for v in &mut all[first..] {
                    v.info[2] |= 512;
                }
            }
        }
        let b = crate::outfit::stand_body(root);
        let model = crate::player_model::Pose::parts_to_humanoid(b.parts);
        let armor = [None, s.gear[sim::things::LEGS].clone(), s.gear[CHEST].clone(), s.gear[HEAD].clone()];
        let ctx = modapi::client::worn::WornCtx { wearer: modapi::client::worn::Wearer::ArmorStand, pose: b.root, model: &model, head: b.head, body: b.body, light, armor, extra: &[] };
        crate::curio::worn_layers(out, modapi::client::render::RenderContent::of(&self.lv.hooks), self.cam, ctx);
        if let Some(look) = s.gear[HEAD].clone().filter(|g| world::reg().item_of(g.id).is_none_or(|i| i.armor.is_none())).and_then(|g| visuals().item(g.id)) {
            let skull = s.gear[HEAD].clone().is_some_and(|g| g.name() != "carved_pumpkin");
            let m = if skull {
                // CustomHeadLayer：头颅比头大一点
                head * Mat4::from_scale(Vec3::new(-1.1875, -1.1875, 1.1875)) * shift(-0.5, 0.0, -0.5)
            } else {
                head * shift(0.0, -0.25, 0.0) * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625)) * shift(-0.5, -0.5, -0.5)
            };
            blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
        }
    }

    /// BeeRenderer + BeeModel。
    fn bee(&self, out: &mut Vec<EntityVertex>, m: &Mob, p: DVec3, yaw: f32, light: [f32; 2]) {
        let baby = m.baby();
        let name = match (m.angry(), m.has(flag::NECTAR)) {
            (true, true) => "entity/bee/bee_angry_nectar",
            (true, false) => "entity/bee/bee_angry",
            (false, true) => "entity/bee/bee_nectar",
            _ => "entity/bee/bee",
        };
        let Some(tex) = (if baby { skin(&format!("{name}_baby")) } else { skin(name) }) else { return };
        let red = if m.hurt > 0 || !m.alive() { [1.0, 0.45, 0.45, 1.0] } else { [1.0; 4] };
        let pi = std::f32::consts::PI;
        let age = (self.lv.time % 72_000) as f32 + self.pt + m.id as f32 * 7.3;
        let flap = (age * 2.1).cos() * pi * 0.15;
        let bob = (age * 0.18).cos();
        let (mut tilt, mut dip, mut legs) = (0.0, 0.0, [pi / 4.0; 3]);
        if !m.angry() {
            (tilt, dip) = (0.1 + bob * pi * 0.025, -bob * 0.9);
            legs = [-bob * pi * 0.1 + pi / 8.0, pi / 4.0, -bob * pi * 0.05 + pi / 4.0];
        }
        let root = self.root(p, yaw, roll(m, self.pt));
        let mut part = |m: Mat4, c: &[Cube]| cubes(out, &m, c, tex, light, red);
        let at = |x: f32, y: f32, z: f32, r: Vec3| PartPose { x, y, z, x_rot: r.x, y_rot: r.y, z_rot: r.z }.matrix();
        let lean = |x: f32| Vec3::new(x, 0.0, 0.0);
        if baby {
            let bone = root * at(0.0, 19.6667 + dip * 0.5, -1.8567, lean(tilt));
            part(bone, &[cube(6.0, 12.0, [1.0, -1.6667, -2.1633], [1.0, 2.0, 2.0], 0.0), cube(0.0, 12.0, [-2.0, -1.6667, -2.1933], [1.0, 2.0, 2.0], 0.0)]);
            let body = bone * at(0.0, 1.3333, 2.3567, Vec3::ZERO);
            part(body, &[cube(0.0, 0.0, [-2.0, -2.0, -2.5], [4.0, 4.0, 5.0], 0.0)]);
            part(bone * at(-1.0, -0.6667, 0.8567, Vec3::new(0.2182, 0.0, flap)), &[cube(3.0, 9.0, [-3.0, 0.0, 0.0], [3.0, 0.0, 3.0], 0.001)]);
            part(bone * at(1.0, -0.6667, 0.8567, Vec3::new(0.2182, 0.0, -flap)) * mirror(), &[cube(3.0, 9.0, [-3.0, 0.0, 0.0], [3.0, 0.0, 3.0], 0.001)]);
            for (k, r) in legs.into_iter().enumerate() {
                part(bone * at(0.0, 3.3333, 1.8567 + k as f32, lean(r)), &[cube(13.0, k as f32, [-1.5, 0.0, 0.0], [3.0, 1.0, 0.0], 0.0)]);
            }
            return;
        }
        let bone = root * at(0.0, 19.0 + dip, 0.0, lean(tilt));
        part(bone, &[cube(0.0, 0.0, [-3.5, -4.0, -5.0], [7.0, 7.0, 10.0], 0.0)]);
        if !m.has(flag::STUNG) {
            part(bone, &[cube(26.0, 7.0, [0.0, -1.0, 5.0], [0.0, 1.0, 2.0], 0.0)]);
        }
        let feel = bone * at(0.0, -2.0, -5.0, lean(if m.angry() { 0.0 } else { bob * pi * 0.03 }));
        part(feel, &[cube(2.0, 0.0, [1.5, -2.0, -3.0], [1.0, 2.0, 3.0], 0.0), cube(2.0, 3.0, [-2.5, -2.0, -3.0], [1.0, 2.0, 3.0], 0.0)]);
        let wing = [cube(0.0, 18.0, [-9.0, 0.0, 0.0], [9.0, 0.0, 6.0], 0.001)];
        part(bone * at(-1.5, -4.0, -3.0, Vec3::new(0.0, 0.0, flap)), &wing);
        part(bone * at(1.5, -4.0, -3.0, Vec3::new(0.0, 0.0, -flap)) * mirror(), &wing);
        for (k, r) in legs.into_iter().enumerate() {
            part(bone * at(1.5, 3.0, k as f32 * 2.0 - 2.0, lean(r)), &[cube(26.0, 1.0 + k as f32 * 2.0, [-5.0, 0.0, 0.0], [7.0, 2.0, 0.0], 0.0)]);
        }
    }

    /// 一根垂下来的绳子（LeashFeatureRenderer）：24 段，一深一浅，横竖两条带子交叉。
    fn rope(&self, out: &mut Vec<EntityVertex>, from: DVec3, to: DVec3, l0: [f32; 2], l1: [f32; 2]) {
        const N: usize = 24;
        let a = (from - self.cam).as_vec3();
        let d = (to - from).as_vec3();
        let flat = Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::X);
        let side = Vec3::new(-flat.z, 0.0, flat.x) * 0.025;
        let at = |i: usize| {
            let t = i as f32 / N as f32;
            let y = if d.y > 0.0 { d.y * t * t } else { d.y - d.y * (1.0 - t) * (1.0 - t) };
            a + Vec3::new(d.x * t, y, d.z * t)
        };
        for i in 0..N {
            let (p, q) = (at(i), at(i + 1));
            let k = if i % 2 == 0 { 0.7 } else { 1.0 };
            let t = i as f32 / N as f32;
            let light = [l0[0] + (l1[0] - l0[0]) * t, l0[1] + (l1[1] - l0[1]) * t];
            let c = [0.5 * k, 0.4 * k, 0.3 * k, 1.0];
            let up = Vec3::Y * 0.025;
            for w in [side + up, side - up] {
                quad(out, [p - w, p + w, q + w, q - w], [[0.0; 2]; 4], Vec3::Y, light, c, [4, 0, 2, 0]);
            }
        }
    }
}

/// 死了往旁边倒。
fn roll(m: &Mob, pt: f32) -> f32 {
    if m.death > 0 { ((m.death as f32 + pt - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0) * 90.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_points_home() {
        const SPAWN: DVec3 = DVec3::new(0.5, 0.0, 0.5);
        let at = DVec3::new(0.5, 0.0, -20.0);
        // 出生点在南边：面朝南 = 指针朝上（原版第 16 帧……第 0 帧都在图上朝下 / 朝上）
        let south = compass_frame(compass(at, 0.0, SPAWN));
        let north = compass_frame(compass(at, 180.0, SPAWN));
        let west = compass_frame(compass(at, 90.0, SPAWN));
        assert_eq!((south + 16) % 32, north);
        assert_eq!((south + 24) % 32, west);
        assert_eq!(south, 16);
    }
}
