//! 能力 player-skin「画出皮肤」的场景测试（openspec 变更 account-client）：从画出来的顶点上量，不开窗口、不用显卡、不要官方 jar。
//! 「取得皮肤」在 `crates/account/tests/scenario/player_skin.rs`。
//!
//! 期望的数字来自原版 26.3 的 `PlayerModel`、`PlayerCapeModel`、`ClientAvatarState`、`AvatarRenderer.extractCapeState`，
//! 披风的公式在这里另写了一遍，不调被测的函数。

use crate::blockitem::Verts;
use crate::camera::{CameraType, Controller};
use crate::curio::{Gear, Worn};
use crate::gui::Gui;
use crate::gui::menu::Menu;
use crate::gui::preview::at_origin;
use crate::hand::Hands;
use crate::modworld::ModRender;
use crate::options::{CAPE, Options};
use crate::player_model::{Show, build, cape_angles};
use crate::skins::{Look, Slot, Wardrobe};
use account::{Image, PlayerSkin, SkinModel};
use glam::{DVec3, Mat4, Quat, Vec3};
use sim::Blocks;
use sim::item::Stack;
use sim::player::{GameMode, Keys, Player};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;
use world::BlockId;

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const LIGHT: [f32; 2] = [1.0, 0.0];
const SHEET: f32 = 1024.0;
/// 第三人称的模型一像素多大：`AvatarRenderer.scale` 是 0.9375。
const PIXEL: f32 = 0.9375 / 16.0;
const STEVE: &str = "entity/player/wide/steve";

// ---------------------------------------------------------------- 贴图

/// 内容由 `n` 定的一张图，`n` 不同就不是同一张。
fn image(width: u32, height: u32, n: u32) -> Arc<Image> {
    Arc::new(Image { width, height, pixels: n.to_le_bytes().repeat((width * height) as usize) })
}

fn skin(model: SkinModel, n: u32) -> PlayerSkin {
    PlayerSkin { body: Some(image(64, 64, n)), model, cape: None, elytra: None, fallback: STEVE.into(), secure: true }
}

fn wardrobe() -> Wardrobe {
    // 不下载，缓存目录不会建
    let cache = std::env::temp_dir().join("rmc-test-player-skin-unused");
    Wardrobe::new(HashMap::from([(STEVE.to_string(), image(64, 64, 0))]), cache).expect("有默认皮肤")
}

/// 有皮肤、披风的一个人，鞘翅贴图可有可无。
fn caped(elytra: bool) -> PlayerSkin {
    PlayerSkin { cape: Some(image(64, 32, 901)), elytra: elytra.then(|| image(64, 32, 902)), ..skin(SkinModel::Wide, 900) }
}

// ---------------------------------------------------------------- 顶点

/// 画出来的一个面。
#[derive(Clone, Debug)]
struct Face {
    /// 在自己那张贴图里占的像素：左、上、右、下。
    px: [i32; 4],
    /// 每个顶点的位置和它在贴图里的像素。
    at: Vec<(Vec3, [i32; 2])>,
    normal: Vec3,
}

impl Face {
    /// 贴图上这个角的顶点。
    fn corner(&self, x: i32, y: i32) -> Vec3 {
        self.at.iter().find(|a| a.1 == [x, y]).unwrap_or_else(|| panic!("{:?} 里没有贴图坐标是 ({x}, {y}) 的顶点", self.px)).0
    }

    fn inside(&self, [x0, y0, x1, y1]: [i32; 4]) -> bool {
        self.px[0] >= x0 && self.px[1] >= y0 && self.px[2] <= x1 && self.px[3] <= y1
    }
}

/// 画的是大图里 `slot` 那一块的面。贴图坐标要正好落在像素的边上。
fn faces(v: &Verts, slot: &Slot) -> Vec<Face> {
    let mut out = Vec::new();
    for q in v.solid.chunks(6).filter(|q| q[0].info[0] == 0) {
        let px = |uv: [f32; 2]| [0, 1].map(|k| (uv[k] - slot.at[k]) * SHEET);
        let size = slot.scale.map(|s| s * SHEET);
        if !q.iter().all(|a| (0..2).all(|k| (-0.01..=size[k] + 0.01).contains(&px(a.uv)[k]))) {
            continue;
        }
        let at: Vec<(Vec3, [i32; 2])> = q
            .iter()
            .map(|a| {
                let p = px(a.uv);
                assert!(p.iter().all(|p| (p - p.round()).abs() < 0.01), "贴图坐标 {p:?} 不在像素的边上");
                (Vec3::from(a.pos), p.map(|p| p.round() as i32))
            })
            .collect();
        let lo = |k: usize| at.iter().map(|a| a.1[k]).min().unwrap();
        let hi = |k: usize| at.iter().map(|a| a.1[k]).max().unwrap();
        out.push(Face { px: [lo(0), lo(1), hi(0), hi(1)], normal: Vec3::from(q[0].normal), at });
    }
    out
}

/// 一个 w×h×d 的盒子在贴图 (u, v) 处展开成的 6 块（`ModelPart.Cube`），排好序。
fn unfold(u: i32, v: i32, [w, h, d]: [i32; 3]) -> Vec<[i32; 4]> {
    let (top, side) = (v + d, v + d + h);
    let mut all = vec![
        [u + d, v, u + d + w, top],
        [u + d + w, v, u + d + w + w, top],
        [u, top, u + d, side],
        [u + d, top, u + d + w, side],
        [u + d + w, top, u + d + w + d, side],
        [u + d + w + d, top, u + d + w + d + w, side],
    ];
    all.sort_unstable();
    all
}

#[track_caller]
fn near(got: f32, want: f32, tolerance: f32, what: &str) {
    assert!((got - want).abs() <= tolerance, "{what}是 {got}，应是 {want}");
}

/// 第三人称画一个人，坐标相对他的脚。
fn third(p: &Player, gear: Gear, pt: f32) -> Verts {
    let mut v = Verts::default();
    build(&mut v, p, pt, p.pos_at(pt as f64), Show::All, 0.0, None, gear, LIGHT, p.y_rot, false, &ModRender::none());
    v
}

fn wearing(look: Look) -> Gear {
    Gear { look, ..Gear::default() }
}

fn first(look: Look) -> Verts {
    let mut v = Verts::default();
    let mut hands = Hands::default();
    hands.look = look;
    hands.build(&mut v, &standing(), 1.0, Mat4::IDENTITY, LIGHT, None, &ModRender::none());
    v
}

// ---------------------------------------------------------------- 世界

/// 低于这个高度的都是石头，往上是空气。
struct Ground(i32);

impl Blocks for Ground {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < self.0 { world::STONE } else { world::AIR }
    }

    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

fn step(p: &mut Player, w: &Ground, keys: Keys) {
    p.tick(w, keys, &sim::player::Options::default());
}

/// 在平地上站到披风完全跟上。
fn standing() -> Player {
    let mut p = Player::new(FEET, GameMode::Survival);
    for _ in 0..80 {
        step(&mut p, &Ground(64), Keys::default());
    }
    assert_eq!(p.pos, FEET, "前提：站着没动");
    p
}

// ---------------------------------------------------------------- 细手臂

/// 一条手臂的内外两层：贴图上从哪起，往外扩多少（`PlayerModel.createMesh`）。
const RIGHT: [(i32, i32, f32); 2] = [(40, 16, 0.0), (40, 32, 0.25)];
const LEFT: [(i32, i32, f32); 2] = [(32, 48, 0.0), (48, 48, 0.25)];

/// 查一条手臂的两层：宽 `w` 像素、高 12，贴图坐标是原版的那几块。`pixel` 是一像素多大。
#[track_caller]
fn check_arm(all: &[Face], layers: [(i32, i32, f32); 2], w: i32, pixel: f32, what: &str) {
    for (u, v, grow) in layers {
        let what = format!("{what}贴图 ({u}, {v}) 那一层");
        let mine: Vec<&Face> = all.iter().filter(|f| f.inside([u, v, u + 16, v + 16])).collect();
        let mut px: Vec<[i32; 4]> = mine.iter().map(|f| f.px).collect();
        px.sort_unstable();
        assert_eq!(px, unfold(u, v, [w, 12, 4]), "{what}的贴图坐标");
        let (x0, y0, x1, y1) = (u + 4, v + 4, u + 4 + w, v + 16);
        let front = mine.iter().find(|f| f.px == [x0, y0, x1, y1]).unwrap();
        let from = front.corner(x0, y0);
        near(from.distance(front.corner(x1, y0)) / pixel, w as f32 + 2.0 * grow, 1e-3, &format!("{what}的宽"));
        near(from.distance(front.corner(x0, y1)) / pixel, 12.0 + 2.0 * grow, 1e-3, &format!("{what}的高"));
    }
}

/// 朝着身体的那一面的四个角。右臂是 +x 面，在正面的右边；左臂是 −x 面，在正面的左边。
fn inner_side(all: &[Face], (u, v, _): (i32, i32, f32), right: bool, w: i32) -> [Vec3; 4] {
    let x = if right { u + 4 + w } else { u };
    let f = all.iter().find(|f| f.px == [x, v + 4, x + 4, v + 16]).expect("有朝身体的那一面");
    [f.corner(x, v + 4), f.corner(x + 4, v + 4), f.corner(x, v + 16), f.corner(x + 4, v + 16)]
}

/// player-skin / 画出皮肤 / 细手臂
#[test]
fn slim_arms_are_three_wide() {
    let mut w = wardrobe();
    let slim = w.look(&skin(SkinModel::Slim, 1), true);
    let wide = w.look(&skin(SkinModel::Wide, 2), true);
    assert!(slim.body.at != [0.0; 2] && slim.body != wide.body, "前提：两张皮肤各占一格，都不是默认的那格");
    let p = standing();
    let [s3, w3] = [slim, wide].map(|l| faces(&third(&p, wearing(l), 1.0), &l.body));
    let [s1, w1] = [slim, wide].map(|l| {
        let v = first(l);
        let f = faces(&v, &l.body);
        assert_eq!((f.len(), v.solid.len()), (12, 72), "第一人称只有一条手臂的两层，都落在这张皮肤的格子里");
        f
    });
    for (all, n, what) in [(&s3, 3, "第三人称细"), (&w3, 4, "第三人称宽")] {
        check_arm(all, RIGHT, n, PIXEL, &format!("{what}右臂"));
        check_arm(all, LEFT, n, PIXEL, &format!("{what}左臂"));
        assert_eq!(all.len(), 12 * 6, "{what}：六个部位各两层，全落在这张皮肤的格子里");
    }
    // 第一人称的手不经过 AvatarRenderer.scale
    check_arm(&s1, RIGHT, 3, 1.0 / 16.0, "第一人称细右臂");
    check_arm(&w1, RIGHT, 4, 1.0 / 16.0, "第一人称宽右臂");
    // PlayerModel.createMesh：细的是外侧少一像素，朝身体的一面不动
    for (slim, wide, layers, right, what) in [(&s3, &w3, RIGHT, true, "第三人称右臂"), (&s3, &w3, LEFT, false, "第三人称左臂"), (&s1, &w1, RIGHT, true, "第一人称右臂")] {
        for l in layers {
            for (a, b) in inner_side(slim, l, right, 3).into_iter().zip(inner_side(wide, l, right, 4)) {
                assert!(a.distance(b) < 1e-5, "{what}：细手臂贴着身体的一面在 {a}，宽的在 {b}");
            }
        }
    }
}

// ---------------------------------------------------------------- 披风的动作

/// `ClientAvatarState` 的披风，照原文另写一份。
#[derive(Clone, Copy)]
struct Avatar {
    now: [f64; 3],
    old: [f64; 3],
}

impl Avatar {
    fn of(p: &Player) -> Avatar {
        Avatar { now: p.cloak.to_array(), old: p.cloak_o.to_array() }
    }

    /// moveCloak：原版在这一刻移动之前调，`pos` 是移动之前的位置。
    fn tick(&mut self, pos: DVec3) {
        self.old = self.now;
        for (k, at) in pos.to_array().into_iter().enumerate() {
            let d = at - self.now[k];
            if d > 10.0 || d < -10.0 {
                self.now[k] = at;
                self.old[k] = at;
            } else {
                self.now[k] += d * 0.25;
            }
        }
    }
}

/// 照 `AvatarRenderer.extractCapeState`：[capeLean, capeLean2, capeFlap]，单位是度。
fn vanilla_cape(p: &Player, a: &Avatar, pt: f32) -> [f32; 3] {
    let (from, to) = (p.old_pos.to_array(), p.pos.to_array());
    let mix = |a: f64, b: f64| a + (b - a) * pt as f64;
    let [dx, dy, dz] = [0, 1, 2].map(|k| mix(a.old[k], a.now[k]) - mix(from[k], to[k]));
    let yaw = body_yaw(p, pt).to_radians();
    let (forward_x, forward_z) = (yaw.sin() as f64, -yaw.cos() as f64);
    // fallFlyingScale：没在滑翔时 getFallFlyingTicks 是 0，部分刻照样算进去
    let fly = ((p.gliding as f32 + pt).powi(2) / 100.0).clamp(0.0, 1.0);
    let lean = ((dx * forward_x + dz * forward_z) as f32 * 100.0 * (1.0 - fly)).clamp(0.0, 150.0);
    let lean2 = ((dx * forward_z - dz * forward_x) as f32 * 100.0).clamp(-20.0, 20.0);
    let bob = p.bob_o + (p.bob - p.bob_o) * pt;
    let walked = p.walk_dist_o + (p.walk_dist - p.walk_dist_o) * pt;
    let flap = (dy as f32 * 10.0).clamp(-6.0, 32.0) + (walked * 6.0).sin() * 32.0 * bob;
    [lean, lean2, flap]
}

fn body_yaw(p: &Player, pt: f32) -> f32 {
    let turn = (p.y_body_rot - p.y_body_rot_o + 180.0).rem_euclid(360.0) - 180.0;
    p.y_body_rot_o + turn * pt
}

/// 这三个角度时披风的 8 个角（相对脚）：`LivingEntityRenderer` 的变换，再接 `PlayerCapeModel` 的盒子、初始姿势和 `setupAnim`。
fn cape_corners(yaw: f32, [lean, lean2, flap]: [f32; 3]) -> Vec<Vec3> {
    let root = Mat4::from_rotation_y((180.0 - yaw).to_radians()) * Mat4::from_scale(Vec3::new(-0.9375, -0.9375, 0.9375)) * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
    let turn = Quat::from_rotation_y(-PI)
        * Quat::from_rotation_x((6.0 + lean / 2.0 + flap).to_radians())
        * Quat::from_rotation_z((lean2 / 2.0).to_radians())
        * Quat::from_rotation_y((180.0 - lean2 / 2.0).to_radians());
    let m = root * Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0 / 16.0)) * Mat4::from_quat(Quat::from_rotation_y(PI) * turn);
    let mut out = Vec::new();
    for x in [-5.0, 5.0] {
        for y in [0.0, 16.0] {
            for z in [-1.0, 0.0] {
                out.push(m.transform_point3(Vec3::new(x, y, z) / 16.0));
            }
        }
    }
    out
}

/// 在几个部分刻上比：算出来的角度、画出来的披风都和原版一样。返回部分刻 1 时原版的角度。
#[track_caller]
fn check_cape(p: &Player, a: &Avatar, gear: Gear, what: &str) -> [f32; 3] {
    let mut last = [0.0; 3];
    for pt in [0.0, 0.5, 1.0] {
        let want = vanilla_cape(p, a, pt);
        let got = cape_angles(p, pt);
        for (k, name) in ["前倾", "侧倾", "掀起"].into_iter().enumerate() {
            near(got[k], want[k], 0.02, &format!("{what}，部分刻 {pt}，{name}"));
        }
        let corners = cape_corners(body_yaw(p, pt), want);
        let drawn = faces(&third(p, gear.clone(), pt), &gear.look.cape.unwrap());
        assert_eq!(drawn.len(), 6, "{what}：披风是一个盒子");
        let at: Vec<Vec3> = drawn.iter().flat_map(|f| f.at.iter().map(|a| a.0)).collect();
        for v in &at {
            assert!(corners.iter().any(|c| c.distance(*v) < 2e-3), "{what}，部分刻 {pt}：披风的顶点 {v} 不是原版的 8 个角 {corners:?}");
        }
        for c in &corners {
            assert!(at.iter().any(|v| c.distance(*v) < 2e-3), "{what}，部分刻 {pt}：原版的角 {c} 没有画");
        }
        last = want;
    }
    last
}

fn cape_gear() -> Gear {
    let look = wardrobe().look(&caped(false), true);
    assert!(look.cape.is_some(), "前提：有披风");
    wearing(look)
}

/// player-skin / 画出皮肤 / 披风的动作：站着不动
#[test]
fn cape_hangs_when_standing() {
    let (p, gear) = (standing(), cape_gear());
    let got = check_cape(&p, &Avatar::of(&p), gear.clone(), "站着");
    assert!(got.iter().all(|a| a.abs() < 0.01), "站着不动时三个角度都是 0，现在是 {got:?}");

    // 只剩 PlayerCapeModel 固定的 6 度。身体朝南，背后是 −z；都换算成模型的像素
    let v = third(&p, gear.clone(), 1.0);
    let body: Vec<Vec3> = faces(&v, &gear.look.body).iter().filter(|f| f.inside([16, 16, 40, 32])).flat_map(|f| f.at.iter().map(|a| a.0)).collect();
    let back = body.iter().map(|v| v.z).fold(f32::MAX, f32::min);
    let neck = body.iter().map(|v| v.y).fold(f32::MIN, f32::max);
    let cape = faces(&v, gear.look.cape.as_ref().unwrap());
    // (离背多远, 比脖子低多少)：盒子高 16、厚 1，绕上边转 6 度，sin 是 0.104528，cos 是 0.994522
    let want = [(0.0, 0.0), (0.9945, -0.1045), (1.6725, 15.9124), (2.6670, 15.8078)];
    let mut seen = [false; 4];
    for (at, _) in cape.iter().flat_map(|f| &f.at) {
        let got = ((back - at.z) / PIXEL, (neck - at.y) / PIXEL);
        let k = want.iter().position(|w| (w.0 - got.0).abs() < 0.01 && (w.1 - got.1).abs() < 0.01);
        seen[k.unwrap_or_else(|| panic!("披风的顶点离背 {}、比脖子低 {} 像素，应是 {want:?} 里的", got.0, got.1))] = true;
        near(at.x.abs() / PIXEL, 5.0, 0.01, "披风的边离正中");
    }
    assert_eq!(seen, [true; 4], "四条边都要有");

    // 贴图：背后看见的是披风贴图的正面 (1, 1) 到 (11, 17)，上边在上
    let mut px: Vec<[i32; 4]> = cape.iter().map(|f| f.px).collect();
    px.sort_unstable();
    assert_eq!(px, unfold(0, 0, [10, 16, 1]), "披风按 64×32 的贴图展开");
    let outside = cape.iter().find(|f| f.normal.z < -0.9).expect("有朝后的一面");
    assert_eq!(outside.px, [1, 1, 11, 17], "背后看见的那一面");
    assert!(outside.corner(1, 1).y > outside.corner(1, 17).y, "贴图的上边在上");

    // CapeLayer：穿着胸甲时整个往上 0.053125、往后 0.06875 格（还要乘 0.9375）
    let armored = faces(&third(&p, Gear { chest: true, ..gear.clone() }, 1.0), gear.look.cape.as_ref().unwrap());
    for (a, b) in armored.iter().zip(&cape) {
        for (a, b) in a.at.iter().zip(&b.at) {
            assert!((a.0 - b.0).distance(Vec3::new(0.0, 0.053125, -0.06875) * 0.9375) < 1e-4, "穿着胸甲挪了 {}", a.0 - b.0);
        }
    }
}

/// player-skin / 画出皮肤 / 披风的动作：往前疾跑
#[test]
fn cape_leans_when_sprinting() {
    let (mut p, gear) = (standing(), cape_gear());
    let mut a = Avatar::of(&p);
    p.y_rot = 30.0;
    let (mut lean, mut side) = (0.0f32, 0.0f32);
    for n in 0..60 {
        // 跑到一半拐弯，看侧倾
        if n == 30 {
            p.y_rot = 100.0;
        }
        a.tick(p.pos);
        step(&mut p, &Ground(64), Keys { forward: true, sprint: true, ..Keys::default() });
        let got = check_cape(&p, &a, gear.clone(), &format!("疾跑第 {n} 刻"));
        (lean, side) = (lean.max(got[0]), side.max(got[1].abs()));
    }
    assert!(p.sprinting && p.on_ground, "前提：在地上疾跑");
    assert!(lean > 40.0 && side > 5.0, "前提：披风真的飘起来了，前倾最大 {lean}，侧倾最大 {side}");
}

/// player-skin / 画出皮肤 / 披风的动作：往下掉
#[test]
fn cape_lifts_when_falling() {
    let gear = cape_gear();
    let mut p = Player::new(DVec3::new(0.5, 300.0, 0.5), GameMode::Survival);
    (p.cloak, p.cloak_o) = (p.pos, p.pos);
    let mut a = Avatar::of(&p);
    let mut flap = 0.0f32;
    for n in 0..40 {
        a.tick(p.pos);
        step(&mut p, &Ground(-1000), Keys::default());
        flap = flap.max(check_cape(&p, &a, gear.clone(), &format!("下落第 {n} 刻"))[2]);
    }
    assert!(p.pos.y < 290.0 && !p.on_ground, "前提：在往下掉");
    near(flap, 32.0, 0.01, "掉得快时披风掀到头");
}

/// player-skin / 画出皮肤 / 披风的动作：瞬移 20 格
#[test]
fn cape_does_not_trail_after_teleport() {
    let (mut p, gear) = (standing(), cape_gear());
    // 对照：挪得不远，披风只跟上 1/4
    let mut near_by = p.clone();
    let from = near_by.cloak.x;
    near_by.pos.x += 8.0;
    step(&mut near_by, &Ground(64), Keys::default());
    near((near_by.cloak.x - from) as f32, 2.0, 1e-3, "挪 8 格后披风跟上的");

    let mut a = Avatar::of(&p);
    p.pos.x += 20.0;
    a.tick(p.pos);
    step(&mut p, &Ground(64), Keys::default());
    assert_eq!((p.cloak.x, p.cloak_o.x), (p.pos.x, p.pos.x), "瞬移后下一刻，披风就在玩家身上，也不从原来的地方插值过来");
    assert!(p.cloak.distance(p.pos) < 1e-6, "另外两个轴本来就跟上了");
    let got = check_cape(&p, &a, gear, "瞬移以后");
    assert!(got.iter().all(|a| a.abs() < 0.01), "披风垂着，现在是 {got:?}");
}

/// 物品栏里的小人换几个朝向，披风的角度都和原来的人在部分刻 1 时一样，画出来也是。返回原版的角度。
#[track_caller]
fn check_preview(p: &Player, a: &Avatar, gear: Gear, what: &str) -> [f32; 3] {
    let want = vanilla_cape(p, a, 1.0);
    for body in [0.0, 163.0, 180.0, 211.5, -75.0] {
        let doll = at_origin(p, body);
        assert_eq!((doll.pos, doll.y_body_rot), (DVec3::ZERO, body), "{what}：小人在原点，身体朝 {body}");
        let got = cape_angles(&doll, 1.0);
        for (k, name) in ["前倾", "侧倾", "掀起"].into_iter().enumerate() {
            near(got[k], want[k], 0.02, &format!("{what}，小人朝 {body}，{name}"));
        }
        let corners = cape_corners(body, want);
        let drawn = faces(&third(&doll, gear.clone(), 1.0), &gear.look.cape.unwrap());
        assert_eq!(drawn.len(), 6, "{what}：小人也有披风");
        for (v, _) in drawn.iter().flat_map(|f| &f.at) {
            assert!(corners.iter().any(|c| c.distance(*v) < 2e-3), "{what}，小人朝 {body}：披风的顶点 {v} 不是原版的 8 个角 {corners:?}");
        }
    }
    want
}

/// player-skin / 画出皮肤 / 披风的动作：物品栏里的小人
///
/// 原版 `InventoryScreen.extractRenderState` 先按玩家真的位置和朝向算好披风的角度（部分刻 1），再换身体朝向。
#[test]
fn preview_keeps_cape_angles() {
    let gear = cape_gear();
    let mut p = Player::new(DVec3::new(120.3, 64.0, -80.7), GameMode::Survival);
    for _ in 0..80 {
        step(&mut p, &Ground(64), Keys::default());
    }
    let still = check_preview(&p, &Avatar::of(&p), gear.clone(), "站着");
    assert!(still.iter().all(|a| a.abs() < 0.01), "站着时披风垂着，现在是 {still:?}");

    p.y_rot = 130.0;
    let mut a = Avatar::of(&p);
    // 前 30 刻在地上跑，后面脚下空了，边往前边往下掉
    for (what, ground, ticks) in [("疾跑", 64, 30), ("下落", -1000, 12)] {
        let mut all_three = 0;
        for n in 0..ticks {
            a.tick(p.pos);
            step(&mut p, &Ground(ground), Keys { forward: true, sprint: true, ..Keys::default() });
            // 身体往左右各偏一点，侧倾才不是 0
            for off in [-10.0, 0.0, 10.0] {
                let mut q = p.clone();
                q.y_body_rot += off;
                q.y_body_rot_o += off;
                let got = check_preview(&q, &a, gear.clone(), &format!("{what}第 {n} 刻，身体偏 {off}"));
                all_three += got.iter().all(|a| a.abs() > 1.0) as u32;
            }
        }
        assert!(all_three >= 3, "前提：{what}时三个角度要都不是 0，现在只有 {all_three} 次");
    }
    assert!(p.pos.y < 62.0 && p.pos.distance(DVec3::ZERO) > 100.0, "前提：在远处往下掉，现在在 {}", p.pos);
}

// ---------------------------------------------------------------- 什么时候不画披风

/// 走相机的真实路径画自己（第三人称）。
fn camera_view(mode: GameMode, look: Look, elytra: bool) -> Verts {
    let mut c = Controller::new(FEET, mode);
    c.camera_type = CameraType::ThirdBack;
    c.hands.look = look;
    if elytra {
        c.game.inv.armor[2] = Stack::named("elytra", 1);
        assert!(c.game.inv.gear().wings, "前提：穿着鞘翅");
    }
    let mut v = Verts::default();
    c.entity_vertices(FEET, &mut v, |_, _, _| (15, 0), None, &mut crate::things::Maps::default());
    v
}

/// 披风那个盒子的面；鞘翅的贴图从 x = 22 起，不会混进来。
fn cape_faces(v: &Verts, slot: &Slot) -> usize {
    faces(v, slot).iter().filter(|f| f.inside([0, 0, 22, 17])).count()
}

/// 两片翅膀的面（`ElytraModel`：贴图 (22, 0)，10×20×2）。
fn wing_faces(v: &Verts, slot: &Slot) -> usize {
    let all = unfold(22, 0, [10, 20, 2]);
    faces(v, slot).iter().filter(|f| all.contains(&f.px)).count()
}

/// player-skin / 画出皮肤 / 什么时候不画披风：开关和旁观
#[test]
fn cape_hidden_by_option_and_spectator() {
    let (mut g, mut o) = (Gui::new(None, None, "zh_cn"), Options::default());
    g.resize(1280, 720);
    let mut w = wardrobe();
    assert!(o.model_part(CAPE), "默认是开着的");
    let on = w.look(&caped(false), o.model_part(CAPE));
    let slot = on.cape.expect("开着就有披风");
    assert_eq!(cape_faces(&camera_view(GameMode::Survival, on, false), &slot), 6, "对照：平时画披风");

    let watching = camera_view(GameMode::Spectator, on, false);
    assert_eq!(cape_faces(&watching, &slot), 0, "旁观时不画披风");
    assert!(!faces(&watching, &on.body).is_empty(), "旁观时头还是画的");

    // 在皮肤设置页里关掉
    let mut m = Menu::title(&mut g, &o, false);
    m.test_open(&mut g, &o, "skin");
    m.test_click(&mut g, &mut o, &format!("Opt(ModelPart({CAPE}))"));
    assert!(!o.model_part(CAPE), "点一下就关了");
    let off = w.look(&caped(false), o.model_part(CAPE));
    assert_eq!((off.cape, off.wings), (None, None), "关了披风，鞘翅也不用它");
    assert_eq!(cape_faces(&camera_view(GameMode::Survival, off, false), &slot), 0, "关掉以后不画披风");
}

/// player-skin / 画出皮肤 / 什么时候不画披风：穿着鞘翅
#[test]
fn elytra_replaces_cape() {
    let mut w = wardrobe();
    // 没有鞘翅贴图：用披风的
    let plain = w.look(&caped(false), true);
    let cape = plain.cape.unwrap();
    let v = camera_view(GameMode::Survival, plain, true);
    assert_eq!((cape_faces(&v, &cape), wing_faces(&v, &cape)), (0, 12), "穿着鞘翅不画披风，两片翅膀用披风的贴图");
    // 有鞘翅贴图：用自己的
    let own = w.look(&caped(true), true);
    let elytra = own.wings.unwrap();
    assert!(elytra != cape, "前提：鞘翅贴图是另一块");
    let v = camera_view(GameMode::Survival, own, true);
    assert_eq!(faces(&v, &cape).len(), 0, "有鞘翅贴图时披风的贴图一点不用");
    assert_eq!(wing_faces(&v, &elytra), 12, "两片翅膀用鞘翅贴图");
    // 关了披风，鞘翅贴图照用
    let off = w.look(&caped(true), false);
    assert_eq!((off.cape, off.wings), (None, Some(elytra)), "披风的开关不管鞘翅贴图");
}

// ---------------------------------------------------------------- 大图

/// `pixels` 里 `slot` 那一块是不是整块都是 `n` 那张图。
fn holds(w: &Wardrobe, slot: &Slot, n: u32) -> bool {
    let [x, y, width, height] = [slot.at[0], slot.at[1], slot.scale[0], slot.scale[1]].map(|v| (v * SHEET) as usize);
    let row = |y: usize| &w.pixels[(y * 1024 + x) * 4..(y * 1024 + x + width) * 4];
    (y..y + height).all(|y| row(y).chunks(4).all(|p| p == n.to_le_bytes()))
}

/// player-skin / 画出皮肤 / 贴图满了
#[test]
fn full_sheet_replaces_least_recent() {
    let mut w = wardrobe();
    // 1024×1024 里 64×64 的有 256 格，默认皮肤占一格
    let people: Vec<PlayerSkin> = (1..=255).map(|n| skin(SkinModel::Slim, n)).collect();
    let looks: Vec<Look> = people.iter().map(|s| w.look(s, true)).collect();
    assert!(looks.iter().all(|l| l.slim && l.body != Look::default().body), "前提：255 张都放下了");
    assert_eq!(w.take_uploads().len(), 256, "前提：连默认的一共传 256 块");

    let newcomer = skin(SkinModel::Slim, 1000);
    assert_eq!(w.look(&newcomer, true), Look::default(), "都在用、放不下：用默认皮肤，手臂也跟着默认的");
    assert!(w.take_uploads().is_empty(), "放不下就什么也不传");

    // 有一个人一分钟没画过，默认皮肤也很久没人用
    let gone = 100;
    w.test_age(people[gone].body.as_ref().unwrap(), Duration::from_secs(60));
    w.test_age(&image(64, 64, 0), Duration::from_secs(60));
    let new = w.look(&newcomer, true);
    assert_eq!((new.body, new.slim), (looks[gone].body, true), "换掉的是最久没用的那张");
    for (i, (s, old)) in people.iter().zip(&looks).enumerate().filter(|(i, _)| *i != gone) {
        assert_eq!(w.look(s, true), *old, "第 {i} 个人正在用，不受影响");
    }
    assert_eq!(w.take_uploads().len(), 1, "只传新来的一块");
    assert!(holds(&w, &new.body, 1000) && holds(&w, &looks[0].body, 1) && holds(&w, &Look::default().body, 0), "别的格子里的内容没有动");
    assert_eq!(w.look(&people[gone], true), Look::default(), "被换掉的再来，又满了，用默认的");
}

/// player-skin / 画出皮肤（需求正文：几个玩家的贴图互不影响）
#[test]
fn players_do_not_share_textures() {
    let mut w = wardrobe();
    let a = w.look(&skin(SkinModel::Slim, 11), true);
    let b = w.look(&caped(false), true);
    w.take_uploads();
    let p = standing();
    let [va, vb] = [a, b].map(|l| third(&p, wearing(l), 1.0));
    assert_eq!((faces(&va, &a.body).len(), va.solid.len()), (72, 72 * 6), "甲只用自己的皮肤，没有披风");
    assert_eq!((faces(&vb, &b.body).len(), faces(&vb, &b.cape.unwrap()).len(), vb.solid.len()), (72, 6, 78 * 6), "乙用自己的皮肤和披风");
    assert!(holds(&w, &a.body, 11) && holds(&w, &b.body, 900) && holds(&w, &b.cape.unwrap(), 901), "大图里各是各的");
}

/// player-skin / 画出皮肤 / 光影包开着
///
/// 没有显卡，只测得到前一半：换了皮肤就给出要传的新的一块，画的位置指着它。
/// 光影包自己抄的那一份跟着大图的版本换（`gfx::pack` 的 `player_version`），由展示清单的截图守。
#[test]
fn changed_skin_is_uploaded_and_used() {
    let mut w = wardrobe();
    let old = w.look(&skin(SkinModel::Wide, 21), true);
    w.take_uploads();
    let new = w.look(&skin(SkinModel::Wide, 22), true);
    assert!(new.body != old.body, "新皮肤在另一格，还在画的旧帧不受影响");
    let sent = w.take_uploads();
    assert_eq!(sent.len(), 1, "只传新的那一块");
    assert_eq!(sent[0].at.map(|v| v as f32), new.body.at.map(|v| v * SHEET), "传到的就是要画的位置");
    assert_eq!((sent[0].image.width, sent[0].image.height), (64, 64));
    assert!(sent[0].image.pixels == image(64, 64, 22).pixels, "传的是新皮肤的内容");
    let v = third(&standing(), wearing(new), 1.0);
    assert_eq!((faces(&v, &new.body).len(), faces(&v, &old.body).len()), (72, 0), "人全用新皮肤画");
}
