//! 沉浸工程传送带的模型：照 ModelConveyor.getBaseConveyor + Basic / Redstone / Split / Vertical / ExtractConveyorRender 现拼。
//! 方块按方块实体（朝向、坡、染色、盖板、两边接不接别的传送带）拼一次存起来（原版 modelCache 按 getModelCacheKey），每帧照着画；
//! 物品按盖板拼（instance == null 那一路：朝北、平、不亮、两边有墙）。

use glam::{DMat4, DVec3, IVec3};
use sim::place::{DOWN, E, N, S, UP, W, ccw, cw};
use sim::tech::conveyor::{Conv, FLAT, UPHILL, conv, transport_dirs};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use world::BlockId;
use world::blocks::{opposite, reg};
use world::visual::{Quad, qflag, visuals};

/// 导出脚本 CONVEYOR_TEX 的顺序。
const T_ON: usize = 0;
const T_OFF: usize = 1;
const T_DROP: usize = 2;
const T_DROP_OFF: usize = 3;
const T_SPLIT: usize = 4;
const T_SPLIT_OFF: usize = 5;
const T_VERT: usize = 6;
const T_VERT_OFF: usize = 7;
const T_CASING_SIDE: usize = 9;
const T_CASING_WALLS: usize = 10;
const T_CASING_FULL: usize = 11;
const T_COLOUR: usize = 12;
const T_SPLIT_WALL: usize = 13;
const T_STEEL: usize = 14;
const T_TURNTABLE: usize = 15;
const T_CURTAIN: usize = 16;
const T_ASSEMBLER: usize = 17;

fn tex(i: usize) -> u32 {
    static T: OnceLock<Vec<u32>> = OnceLock::new();
    let t = T.get_or_init(|| {
        world::tech::model_alt("ie/dyn/conveyor_tex").and_then(|a| visuals().alts.get(a)).map_or_else(Vec::new, |l| crate::blockitem::quads(l).map(|q| q.layer).collect())
    });
    t.get(i).copied().unwrap_or(0)
}

/// 贴图层 + 额外的四边形标志（盖板：镂空 / 半透明）。
type Sprite = (u32, u32);

fn sp(i: usize) -> Sprite {
    (tex(i), qflag::CUTOUT)
}

const WHITE: u32 = 0xFF_FFFF;

/// Utils.rotateFacingTowardsDir（传送带朝向都是水平的）。
fn turn(f: usize, facing: usize) -> usize {
    if f == UP || f == DOWN {
        return f;
    }
    match facing {
        S => cw(cw(f)),
        W => ccw(f),
        E => cw(f),
        _ => f,
    }
}

/// Matrix4(facing) / ClientUtils.rotateTo(facing)：绕方块中心转（北不转，南 π，东 -π/2，西 +π/2）。
fn facing_mat(f: usize) -> DMat4 {
    let a = match f {
        S => std::f64::consts::PI,
        E => -std::f64::consts::FRAC_PI_2,
        W => std::f64::consts::FRAC_PI_2,
        _ => 0.0,
    };
    DMat4::from_translation(DVec3::splat(0.5)) * DMat4::from_rotation_y(a) * DMat4::from_translation(DVec3::splat(-0.5))
}

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

/// ModelUtils.createBakedQuad：uvs = (u0, v0, u1, v1) 像素；invert 倒过来绕。
fn quad(out: &mut Vec<Quad>, m: &DMat4, p: [DVec3; 4], face: usize, s: Sprite, uvs: [f64; 4], tint: u32, invert: bool) {
    let p = p.map(|x| m.transform_point3(x));
    let uv = |i: usize| -> [f32; 2] {
        let u = if i > 1 { uvs[2] } else { uvs[0] };
        let vv = if i == 1 || i == 2 { uvs[3] } else { uvs[1] };
        [(u / 16.0) as f32, (vv / 16.0) as f32]
    };
    let order = if invert { [3, 2, 1, 0] } else { [0, 1, 2, 3] };
    out.push(Quad {
        pos: order.map(|i| p[i].as_vec3().to_array()),
        uv: order.map(uv),
        layer: s.0,
        flags: face as u32 | (face as u32) << qflag::SHADE | s.1,
        tint,
        pad: 0,
    });
}

/// ModelUtils.createBakedBox。
fn bbox(out: &mut Vec<Quad>, from: DVec3, to: DVec3, m: &DMat4, facing: usize, tf: &dyn Fn([DVec3; 4]) -> [DVec3; 4], get: &dyn Fn(usize) -> Option<Sprite>, tint: u32) {
    let mut vs = [v(from.x, from.y, from.z), v(from.x, from.y, to.z), v(to.x, from.y, to.z), v(to.x, from.y, from.z)];
    if let Some(s) = get(DOWN) {
        quad(out, m, tf(vs), turn(DOWN, facing), s, [from.x * 16.0, 16.0 - from.z * 16.0, to.x * 16.0, 16.0 - to.z * 16.0], tint, true);
    }
    for x in &mut vs {
        x.y = to.y;
    }
    if let Some(s) = get(UP) {
        quad(out, m, tf(vs), turn(UP, facing), s, [from.x * 16.0, from.z * 16.0, to.x * 16.0, to.z * 16.0], tint, false);
    }
    let mut vs = [v(to.x, to.y, from.z), v(to.x, from.y, from.z), v(from.x, from.y, from.z), v(from.x, to.y, from.z)];
    if let Some(s) = get(N) {
        quad(out, m, tf(vs), turn(N, facing), s, [from.x * 16.0, 16.0 - to.y * 16.0, to.x * 16.0, 16.0 - from.y * 16.0], tint, false);
    }
    for x in &mut vs {
        x.z = to.z;
    }
    if let Some(s) = get(S) {
        quad(out, m, tf(vs), turn(S, facing), s, [to.x * 16.0, 16.0 - to.y * 16.0, from.x * 16.0, 16.0 - from.y * 16.0], tint, true);
    }
    let mut vs = [v(from.x, to.y, to.z), v(from.x, from.y, to.z), v(from.x, from.y, from.z), v(from.x, to.y, from.z)];
    if let Some(s) = get(W) {
        quad(out, m, tf(vs), turn(W, facing), s, [to.z * 16.0, 16.0 - to.y * 16.0, from.z * 16.0, 16.0 - from.y * 16.0], tint, true);
    }
    for x in &mut vs {
        x.x = to.x;
    }
    if let Some(s) = get(E) {
        quad(out, m, tf(vs), turn(E, facing), s, [16.0 - to.z * 16.0, 16.0 - to.y * 16.0, 16.0 - from.z * 16.0, 16.0 - from.y * 16.0], tint, false);
    }
}

fn same(x: [DVec3; 4]) -> [DVec3; 4] {
    x
}

/// DyeColor.getTextureDiffuseColor → 0xBBGGRR。
pub(crate) fn dye_tint(d: u8) -> u32 {
    let c = sim::backpack::dye_color(&format!("{}_dye", sim::uses::DYES[d as usize])).unwrap_or(0xFF_FFFF);
    (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF
}

/// ModelConveyor.getBaseConveyor。
#[allow(clippy::too_many_arguments)]
fn base(out: &mut Vec<Quad>, facing: usize, length: f64, m: &DMat4, dir: i32, belt: usize, walls: [bool; 2], corners: [bool; 2], dye: Option<u8>) {
    let c1 = sp(T_CASING_SIDE);
    let c2 = sp(T_CASING_WALLS);
    let tb = sp(belt);
    let top_tex = if dye.is_some() { sp(T_COLOUR) } else { c2 };
    let top_col = dye.map_or(WHITE, dye_tint);
    let col = WHITE;
    let zl = 1.0 - length;
    let row = |x0: f64, x1: f64, y: f64, z0: f64, z1: f64| [v(x0, y, z0), v(x0, y, z1), v(x1, y, z1), v(x1, y, z0)];
    let mut bottom = row(0.0, 1.0, 0.0, zl, 1.0);
    let mut bottom_belt = row(0.0625, 0.9375, 0.0, zl, 1.0);
    let mut top = row(0.0, 1.0, 0.125, zl, 1.0);
    let mut top_belt = row(0.0625, 0.9375, 0.125, zl, 1.0);
    let mut corner = row(0.0, 1.0, 0.1875, zl, 1.0);
    let mut corner_belt = row(0.0625, 0.9375, 0.1875, zl, 1.0);
    let zw = zl + 0.0625;
    let mut wall_outer = row(0.0, 1.0, 0.125, zw, 0.9375);
    let mut wall_inner = row(0.0625, 0.9375, 0.125, zw, 0.9375);
    let mut wall_outer_top = row(0.0, 1.0, 0.1875, zw, 0.9375);
    let mut wall_inner_top = row(0.0625, 0.9375, 0.1875, zw, 0.9375);
    if dir != FLAT {
        let up = dir == UPHILL;
        let elevated: [usize; 2] = if up { [0, 3] } else { [1, 2] };
        for i in elevated {
            for a in [&mut bottom, &mut bottom_belt, &mut top, &mut top_belt, &mut corner, &mut corner_belt] {
                a[i].y += length;
            }
        }
        for a in [&mut wall_outer, &mut wall_inner, &mut wall_outer_top, &mut wall_inner_top] {
            for (i, p) in a.iter_mut().enumerate() {
                p.y += if i != 0 && i != 3 { if up { 0.0625 } else { length - 0.0625 } } else if up { length - 0.0625 } else { 0.0625 };
            }
        }
    }
    let ls = length * 16.0;
    let q = |out: &mut Vec<Quad>, p: [DVec3; 4], f: usize, s: Sprite, uv: [f64; 4], c: u32, inv: bool| quad(out, m, p, f, s, uv, c, inv);
    let [b, bb, t, tbt, c, cb, wo, wi, wot, wit] = [bottom, bottom_belt, top, top_belt, corner, corner_belt, wall_outer, wall_inner, wall_outer_top, wall_inner_top];
    q(out, bb, turn(DOWN, facing), tb, [1.0, 0.0, 15.0, ls], col, true);
    q(out, b, turn(DOWN, facing), c2, [0.0, 0.0, 16.0, ls], col, true);
    q(out, t, turn(UP, facing), tb, [0.0, ls, 16.0, 0.0], col, false);
    q(out, [b[0], b[1], t[1], t[0]], turn(W, facing), c1, [0.0, 0.0, 2.0, ls], col, false);
    q(out, [b[2], b[3], t[3], t[2]], turn(E, facing), c1, [0.0, 0.0, 2.0, ls], col, false);
    let fu = (1.0 - length) * 16.0;
    q(out, [bb[0], tbt[0], tbt[3], bb[3]], facing, tb, [1.0, fu + 2.0, 15.0, fu], col, false);
    q(out, [b[0], t[0], t[3], b[3]], facing, c2, [0.0, 2.0, 16.0, 0.0], col, false);
    q(out, [bb[1], tbt[1], tbt[2], bb[2]], opposite(facing), tb, [1.0, 0.0, 15.0, 2.0], col, true);
    q(out, [b[1], t[1], t[2], b[2]], opposite(facing), c2, [0.0, 0.0, 16.0, 2.0], col, true);
    let o = opposite(facing);
    if corners[0] {
        q(out, [wot[1], c[1], cb[1], wit[1]], turn(UP, facing), top_tex, [0.0, 1.0, 1.0, 0.0], top_col, false);
        q(out, [wot[2], c[2], cb[2], wit[2]], turn(UP, facing), top_tex, [15.0, 1.0, 16.0, 0.0], top_col, true);
        q(out, [t[1], c[1], cb[1], tbt[1]], o, c2, [0.0, 2.0, 1.0, 3.0], col, true);
        q(out, [t[2], c[2], cb[2], tbt[2]], o, c2, [15.0, 2.0, 16.0, 3.0], col, false);
        q(out, [wo[1], wot[1], wit[1], wi[1]], o, c2, [0.0, 2.0, 1.0, 3.0], col, false);
        q(out, [wo[2], wot[2], wit[2], wi[2]], o, c2, [15.0, 2.0, 16.0, 3.0], col, true);
        q(out, [wo[1], t[1], c[1], wot[1]], turn(W, facing), c1, [0.0, 2.0, 1.0, 3.0], col, false);
        q(out, [wi[1], tbt[1], cb[1], wit[1]], turn(E, facing), c1, [15.0, 2.0, 16.0, 3.0], col, true);
        q(out, [t[2], wo[2], wot[2], c[2]], turn(E, facing), c1, [15.0, 2.0, 16.0, 3.0], col, false);
        q(out, [tbt[2], wi[2], wit[2], cb[2]], turn(W, facing), c1, [0.0, 2.0, 1.0, 3.0], col, true);
    }
    if corners[1] {
        q(out, [wot[3], c[3], cb[3], wit[3]], turn(UP, facing), top_tex, [0.0, 16.0, 1.0, 15.0], top_col, false);
        q(out, [wot[0], c[0], cb[0], wit[0]], turn(UP, facing), top_tex, [15.0, 16.0, 16.0, 15.0], top_col, true);
        q(out, [t[3], c[3], cb[3], tbt[3]], o, c2, [0.0, 2.0, 1.0, 3.0], col, true);
        q(out, [t[0], c[0], cb[0], tbt[0]], o, c2, [15.0, 2.0, 16.0, 3.0], col, false);
        q(out, [wo[3], wot[3], wit[3], wi[3]], o, c2, [0.0, 2.0, 1.0, 3.0], col, false);
        q(out, [wo[0], wot[0], wit[0], wi[0]], o, c2, [15.0, 2.0, 16.0, 3.0], col, true);
        q(out, [wo[3], t[3], c[3], wot[3]], turn(W, facing), c1, [0.0, 2.0, 1.0, 3.0], col, false);
        q(out, [wi[3], tbt[3], cb[3], wit[3]], turn(E, facing), c1, [15.0, 2.0, 16.0, 3.0], col, true);
        q(out, [t[0], wo[0], wot[0], c[0]], turn(E, facing), c1, [15.0, 2.0, 16.0, 3.0], col, false);
        q(out, [tbt[0], wi[0], wit[0], cb[0]], turn(W, facing), c1, [0.0, 2.0, 1.0, 3.0], col, true);
    }
    if walls[0] {
        q(out, [wot[0], wot[1], wit[1], wit[0]], turn(UP, facing), top_tex, [0.0, 15.0, 1.0, 1.0], top_col, false);
        q(out, [wo[0], wo[1], wot[1], wot[0]], turn(W, facing), c1, [2.0, 15.0, 3.0, 1.0], col, false);
        q(out, [wi[0], wi[1], wit[1], wit[0]], turn(E, facing), c1, [2.0, 15.0, 3.0, 1.0], col, true);
    }
    if walls[1] {
        q(out, [wot[2], wot[3], wit[3], wit[2]], turn(UP, facing), top_tex, [15.0, 15.0, 16.0, 1.0], top_col, false);
        q(out, [wi[3], wi[2], wit[2], wit[3]], turn(W, facing), c1, [2.0, 15.0, 3.0, 1.0], col, false);
        q(out, [wo[3], wo[2], wot[2], wot[3]], turn(E, facing), c1, [2.0, 15.0, 3.0, 1.0], col, true);
    }
}

/// 一条传送带要画成什么样（getModelCacheKey 里那些）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    kind: Conv,
    /// None = 物品（没有方块实体）。
    placed: bool,
    facing: usize,
    dir: i32,
    active: bool,
    walls: [bool; 2],
    dye: Option<u8>,
    /// 盖板（物品编号）。
    cover: Option<BlockId>,
    panel_right: bool,
    /// 抽取带：从哪面抽、伸进去几个 1/16。
    extract: (usize, i32),
    /// 竖直带：底下画不画那截平带、正对着进来的、底下两边的墙。
    bottom: Option<(bool, bool, bool)>,
}

/// 盖板方块每面的贴图（makeCoverTextureGetter：各面最后一个四边形的贴图，没有就用粒子贴图）。
fn cover_sprites(item: BlockId) -> Option<[Sprite; 6]> {
    let look = visuals().item(item)?;
    let mut s: [Option<Sprite>; 6] = [None; 6];
    let mut any = None;
    for q in crate::blockitem::quads(look) {
        let f = (q.layer, q.flags & (qflag::CUTOUT | qflag::TRANSLUCENT));
        s[q.dir().min(5)] = Some(f);
        any = Some(f);
    }
    let any = any?;
    Some(s.map(|x| x.unwrap_or(any)))
}

/// BasicConveyorRender.addCoverToQuads。
fn add_cover(out: &mut Vec<Quad>, k: &Key) {
    let Some(sprites) = k.cover.and_then(cover_sprites) else { return };
    let get = |d: usize| Some(sprites[d]);
    let hget = |d: usize| if d == UP || d == DOWN { None } else { Some(sprites[d]) };
    let m = facing_mat(k.facing);
    let dir = k.dir;
    let tf = move |vs: [DVec3; 4]| -> [DVec3; 4] {
        if dir == FLAT {
            return vs;
        }
        let z = if dir == UPHILL { 0.0 } else { 1.0 };
        vs.map(|p| v(p.x, p.y + if p.z == z { 1.0 } else { 0.0 }, p.z))
    };
    let f = k.facing;
    bbox(out, v(0.0, 0.75, 0.0), v(1.0, 1.0, 1.0), &m, f, &tf, &get, WHITE);
    if k.walls[0] {
        bbox(out, v(0.0, 0.1875, 0.0), v(0.0625, 0.75, 1.0), &m, f, &tf, &hget, WHITE);
    } else {
        bbox(out, v(0.0, 0.1875, 0.0), v(0.0625, 0.75, 0.0625), &m, f, &same, &hget, WHITE);
        bbox(out, v(0.0, 0.1875, 0.9375), v(0.0625, 0.75, 1.0), &m, f, &same, &hget, WHITE);
    }
    if k.walls[1] {
        bbox(out, v(0.9375, 0.1875, 0.0), v(1.0, 0.75, 1.0), &m, f, &tf, &hget, WHITE);
    } else {
        bbox(out, v(0.9375, 0.1875, 0.0), v(1.0, 0.75, 0.0625), &m, f, &same, &hget, WHITE);
        bbox(out, v(0.9375, 0.1875, 0.9375), v(1.0, 0.75, 1.0), &m, f, &same, &hget, WHITE);
    }
}

/// 导出的模型（红石带面板）按矩阵搬进来。
fn add_model(out: &mut Vec<Quad>, name: &str, m: &DMat4) {
    let Some(look) = world::tech::model_alt(name).and_then(|a| visuals().alts.get(a)) else { return };
    for q in crate::blockitem::quads(look) {
        let mut q = *q;
        q.pos = q.pos.map(|p| m.transform_point3(DVec3::from(p.map(|x| x as f64))).as_vec3().to_array());
        q.flags = q.flags & !(7 << qflag::SHADE) | 7 << qflag::SHADE;
        out.push(q);
    }
}

fn build(k: &Key) -> Vec<Quad> {
    let mut out = Vec::new();
    let f = k.facing;
    let (on, off) = match k.kind {
        Conv::Dropper => (T_DROP, T_DROP_OFF),
        Conv::Splitter => (T_SPLIT, T_SPLIT_OFF),
        Conv::Vertical => (T_VERT, T_VERT_OFF),
        _ => (T_ON, T_OFF),
    };
    let mut m = facing_mat(f);
    if k.kind == Conv::Vertical {
        // VerticalConveyorRender.modifyBaseRotationMatrix：竖起来贴着前面
        m = m * DMat4::from_translation(DVec3::Y) * DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2);
    }
    base(&mut out, f, 1.0, &m, k.dir, if k.active { on } else { off }, k.walls, [true, true], k.dye);
    match k.kind {
        Conv::Redstone => {
            // RedstoneConveyorRender：面板模型按 (面板在右 ? 朝向 : 反向) 的 y + 180 转；亮着才有灯
            let d = if k.panel_right { f } else { opposite(f) };
            let yrot = match d {
                S => 0.0,
                W => 90.0,
                N => 180.0,
                _ => 270.0,
            };
            let pm = DMat4::from_translation(DVec3::splat(0.5)) * DMat4::from_rotation_y(-((yrot + 180.0f64) % 360.0).to_radians()) * DMat4::from_translation(DVec3::splat(-0.5));
            add_model(&mut out, "ie/dyn/conveyor_panel", &pm);
            if k.active {
                add_model(&mut out, "ie/dyn/conveyor_lamp", &pm);
            }
            add_cover(&mut out, k);
        }
        Conv::Splitter => {
            split(&mut out, f);
            add_cover(&mut out, k);
        }
        Conv::Extract => {
            extract(&mut out, k);
            add_cover(&mut out, k);
        }
        Conv::Vertical => vertical(&mut out, k),
        _ => add_cover(&mut out, k),
    }
    out
}

/// SplitConveyorRender.modifyQuads。
fn split(out: &mut Vec<Quad>, f: usize) {
    let m = facing_mat(f);
    let wall = sp(T_SPLIT_WALL);
    let mut tmp = Vec::new();
    quad(&mut tmp, &m, [v(0.0625, 0.0, 0.0), v(0.0625, 0.0, 1.0), v(0.9375, 0.0, 1.0), v(0.9375, 0.0, 0.0)], turn(DOWN, f), sp(T_CASING_FULL), [1.0, 0.0, 15.0, 16.0], WHITE, true);
    out[0] = tmp.pop().unwrap();
    quad(out, &m, [v(0.0625, 0.1875, 0.0), v(0.0625, 0.1875, 1.0), v(0.9375, 0.1875, 1.0), v(0.9375, 0.1875, 0.0)], UP, wall, [1.0, 16.0, 15.0, 0.0], WHITE, false);
    quad(&mut tmp, &m, [v(0.0625, 0.0, 0.0), v(0.0625, 0.1875, 0.0), v(0.9375, 0.1875, 0.0), v(0.9375, 0.0, 0.0)], f, sp(T_CASING_SIDE), [1.0, 16.0, 15.0, 13.0], WHITE, false);
    out[5] = tmp.pop().unwrap();
    let mut a = [v(0.0625, 0.125, 0.0), v(0.0625, 0.1875, 0.0), v(0.9375, 0.1875, 0.0), v(0.9375, 0.125, 0.0)];
    let mut b = [v(0.5, 0.125, 0.0), v(0.5, 0.125, 0.5), v(0.5, 0.1875, 0.5), v(0.5, 0.1875, 0.0)];
    let mut c = b;
    for i in 0..8 {
        for iv in 0..4 {
            a[iv].z = (i + 1) as f64 * 0.0625;
            b[iv].x += 0.0625;
            c[iv].x -= 0.0625;
        }
        let vv = 16.0 - i as f64;
        quad(out, &m, a, f, wall, [1.0, vv - 1.0, 15.0, vv], WHITE, true);
        if i < 7 {
            let u = 8.0 - i as f64;
            quad(out, &m, b, f, wall, [u - 1.0, 16.0, u, 8.0], WHITE, true);
            quad(out, &m, c, f, wall, [u - 1.0, 16.0, u, 8.0], WHITE, false);
        }
    }
}

/// ExtractConveyorRender.modifyQuads。
fn extract(out: &mut Vec<Quad>, k: &Key) {
    let ed = if k.placed { k.extract.0 } else { S };
    let m = facing_mat(ed);
    let ext = k.extract.1 as f64 / 16.0;
    let f = k.facing;
    let steel = sp(T_STEEL);
    let casing = sp(T_TURNTABLE);
    let casing_get = |d: usize| Some(if d == N || d == S { steel } else { casing });
    let vt = move |vs: [DVec3; 4]| -> [DVec3; 4] { if ext == 0.0 { vs } else { vs.map(|p| v(p.x, p.y, p.z - ext)) } };
    let ct = move |vs: [DVec3; 4]| -> [DVec3; 4] { vs.map(|p| v(p.x, p.y - 0.25, p.z - 0.625 - ext)) };
    bbox(out, v(0.0625, 0.375, 0.625), v(0.1875, 1.0, 1.0), &m, f, &ct, &casing_get, WHITE);
    bbox(out, v(0.8125, 0.375, 0.625), v(0.9375, 1.0, 1.0), &m, f, &ct, &casing_get, WHITE);
    bbox(out, v(0.1875, 0.875, 0.625), v(0.8125, 1.0, 1.0), &m, f, &ct, &casing_get, WHITE);
    if ext > 0.0 {
        let belt = sp(if k.active { T_ON } else { T_OFF });
        let ext_get = |d: usize| if d == UP || d == DOWN { None } else { Some(if d == N || d == S { steel } else { casing }) };
        let mut vs = [v(0.0625, 0.0, -ext), v(0.0625, 0.0, 0.0), v(0.9375, 0.0, 0.0), v(0.9375, 0.0, -ext)];
        quad(out, &m, vs, turn(DOWN, f), belt, [15.0, ext * 16.0, 1.0, 0.0], WHITE, true);
        for p in &mut vs {
            p.y = 0.125;
        }
        quad(out, &m, vs, turn(UP, f), belt, [15.0, (1.0 - ext) * 16.0, 1.0, 16.0], WHITE, false);
        bbox(out, v(0.0625, 0.25, 0.625), v(0.9375, 0.375, 0.625 + ext), &m, f, &ct, &ext_get, WHITE);
    }
    let mut vs = [v(0.8125, 0.625, 0.03125), v(0.8125, 0.125, 0.03125), v(0.1875, 0.125, 0.03125), v(0.1875, 0.625, 0.03125)];
    let asm = sp(T_ASSEMBLER);
    quad(out, &m, vt(vs), turn(N, f), asm, [15.25, 13.25, 12.75, 15.25], WHITE, false);
    for p in &mut vs {
        p.z = 0.0625;
    }
    quad(out, &m, vt(vs), turn(S, f), asm, [12.75, 13.25, 15.25, 15.25], WHITE, true);
    let curtain = sp(T_CURTAIN);
    for i in 0..5 {
        let off = i as f64 * 0.125;
        bbox(out, v(0.203125 + off, 0.1875, 0.09375), v(0.296875 + off, 0.625, 0.125), &m, f, &vt, &|_| Some(curtain), WHITE);
    }
}

/// VerticalConveyorRender.modifyQuads（底下那截平带 + 盖板）。
fn vertical(out: &mut Vec<Quad>, k: &Key) {
    let f = k.facing;
    let mut walls = [true, true];
    let render_bottom = k.bottom.is_some();
    if let Some((_, w0, w1)) = k.bottom {
        walls = [w0, w1];
        base(out, f, 0.875, &facing_mat(f), FLAT, if k.active { T_ON } else { T_OFF }, walls, [true, false], k.dye);
    }
    let Some(sprites) = k.cover.and_then(cover_sprites) else { return };
    let get = |d: usize| Some(sprites[d]);
    let m = facing_mat(f);
    let b = |out: &mut Vec<Quad>, a: DVec3, z: DVec3| bbox(out, a, z, &m, f, &same, &get, WHITE);
    if !render_bottom {
        b(out, v(0.0, 0.0, 0.75), v(1.0, 1.0, 1.0));
        b(out, v(0.0, 0.0, 0.1875), v(0.0625, 1.0, 0.75));
        b(out, v(0.9375, 0.0, 0.1875), v(1.0, 1.0, 0.75));
    } else {
        let straight = k.bottom.is_some_and(|x| x.0);
        b(out, v(0.0625, 0.9375, 0.75), v(0.9375, 1.0, 0.9375));
        if !straight {
            b(out, v(0.0, 0.1875, 0.9375), v(1.0, 1.0, 1.0));
        } else {
            b(out, v(0.0, 0.75, 0.9375), v(1.0, 1.0, 1.0));
            b(out, v(0.0, 0.1875, 0.9375), v(0.0625, 0.75, 1.0));
            b(out, v(0.9375, 0.1875, 0.9375), v(1.0, 0.75, 1.0));
        }
        if walls[0] {
            b(out, v(0.0, 0.1875, 0.1875), v(0.0625, 1.0, 0.9375));
        } else {
            b(out, v(0.0, 0.75, 0.1875), v(0.0625, 1.0, 0.9375));
        }
        if walls[1] {
            b(out, v(0.9375, 0.1875, 0.1875), v(1.0, 1.0, 0.9375));
        } else {
            b(out, v(0.9375, 0.75, 0.1875), v(1.0, 1.0, 0.9375));
        }
    }
}

fn cached(k: Key) -> Arc<Vec<Quad>> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<Vec<Quad>>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap();
    if c.len() > 4096 {
        c.clear();
    }
    c.entry(k).or_insert_with(|| Arc::new(build(&k))).clone()
}

/// 世界里看邻居用。
pub struct Around<'a> {
    pub get: &'a dyn Fn(IVec3) -> BlockId,
    /// 邻居传送带的 v[0]（坡）。
    pub v0: &'a dyn Fn(IVec3) -> i32,
}

impl Around<'_> {
    fn outputs(&self, q: IVec3) -> Vec<usize> {
        let id = (self.get)(q);
        if conv(id).is_none() {
            return Vec::new();
        }
        transport_dirs(id, (self.v0)(q))
    }

    /// ConveyorHandler.connectsToConveyor：那边没有往这边送东西的传送带 = 要画墙。
    fn connects(&self, q: IVec3, side: usize) -> bool {
        if conv((self.get)(q)).is_some() {
            let mut b = false;
            for f in self.outputs(q) {
                if f == opposite(side) {
                    b = true;
                } else if f == UP {
                    b = false;
                }
            }
            return !b;
        }
        let d = q - IVec3::Y;
        if conv((self.get)(d)).is_some() {
            let n = self.outputs(d).into_iter().filter(|&f| f == opposite(side) || f == UP).count();
            return n < 2;
        }
        true
    }

    /// VerticalConveyor.isInwardConveyor。
    fn inward(&self, p: IVec3, f: usize) -> bool {
        let q = p + sim::place::vec(f);
        if conv((self.get)(q)).is_some() && self.outputs(q).iter().any(|&f2| f == opposite(f2)) {
            return true;
        }
        let d = q - IVec3::Y;
        if conv((self.get)(d)).is_some() {
            let mut b = 0;
            for f2 in self.outputs(d) {
                if f == opposite(f2) || f2 == UP {
                    b += 1;
                }
                if b == 2 {
                    return true;
                }
            }
        }
        false
    }

    /// VerticalConveyor.renderBottomBelt。
    fn bottom_belt(&self, p: IVec3, facing: usize) -> bool {
        let d = p - IVec3::Y;
        if conv((self.get)(d)).is_some() && self.outputs(d).contains(&UP) {
            return false;
        }
        [S, W, N, E].into_iter().any(|f| f != facing && self.inward(p, f))
    }

    /// 抽取带伸进旁边方块的长度（getExtensionIntoBlock），单位 1/16。
    fn extension(&self, p: IVec3, ed: usize) -> i32 {
        let q = p + sim::place::vec(ed);
        let id = (self.get)(q);
        if id == world::AIR || !holds_items(id) {
            return 0;
        }
        let boxes = reg().outline(id);
        if boxes.is_empty() {
            return 0;
        }
        let (mut lo, mut hi) = ([1.0f32; 3], [0.0f32; 3]);
        for b in boxes {
            for i in 0..3 {
                lo[i] = lo[i].min(b[i]);
                hi[i] = hi[i].max(b[i + 3]);
            }
        }
        let mut e = match ed {
            N => 1.0 - hi[2] as f64,
            S => lo[2] as f64,
            W => 1.0 - hi[0] as f64,
            _ => lo[0] as f64,
        };
        e = e.min(0.25);
        let r = e % 0.0625;
        if r < e {
            e = r + 0.0625;
        }
        (e * 16.0).round() as i32
    }
}

/// 有物品口的方块（world.getCapability(ItemHandler.BLOCK) != null 的粗略版）。
fn holds_items(id: BlockId) -> bool {
    use sim::level::{Kind, kind};
    let k = kind(id);
    k == Kind::IeMultiblock || sim::level::slot_count(id) > 0 && !matches!(k, Kind::Campfire | Kind::Pan | Kind::Grill | Kind::Toaster | Kind::Board | Kind::Dish | Kind::Backpack)
}

/// 方块：照着方块实体拼（存起来，下次一样就直接用）。
pub fn block_quads(p: IVec3, id: BlockId, be: &sim::level::BlockEntity, a: &Around) -> Option<Arc<Vec<Quad>>> {
    let kind = conv(id)?;
    let t = be.tech.as_deref();
    let tv = t.map_or([0; 8], |t| t.v);
    let facing = sim::place::facing_of(id);
    let dir = match kind {
        Conv::Basic | Conv::Dropper => tv[0],
        _ => FLAT,
    };
    let active = kind != Conv::Redstone || tv[3] == 0;
    let panel_right = tv[4] == 0;
    let extract_dir = match tv[6] {
        1 => cw(facing),
        3 => ccw(facing),
        _ => opposite(facing),
    };
    // shouldRenderWall
    let default_wall = |w: usize| -> bool {
        if dir != FLAT {
            return true;
        }
        let side = if w == 0 { ccw(facing) } else { cw(facing) };
        a.connects(p + sim::place::vec(side), side)
    };
    let wall = |w: usize| -> bool {
        match kind {
            Conv::Splitter => false,
            Conv::Vertical => true,
            Conv::Redstone if (panel_right && w == 1) || (!panel_right && w == 0) => true,
            Conv::Extract => (if w == 0 { ccw(facing) } else { cw(facing) }) != extract_dir && default_wall(w),
            _ => default_wall(w),
        }
    };
    let bottom = (kind == Conv::Vertical && a.bottom_belt(p, facing)).then(|| (a.inward(p, opposite(facing)), default_wall(0), default_wall(1)));
    let k = Key {
        kind,
        placed: true,
        facing,
        dir,
        active,
        walls: [wall(0), wall(1)],
        dye: (tv[1] > 0).then(|| (tv[1] - 1) as u8),
        cover: be.items.first().copied().flatten().map(|s| s.id),
        panel_right,
        extract: if kind == Conv::Extract { (extract_dir, a.extension(p, extract_dir)) } else { (0, 0) },
        bottom,
    };
    Some(cached(k))
}

/// 物品（ModelConveyor 的 ItemOverrides：按盖板）。
pub fn item_quads(id: BlockId, tag: u32) -> Vec<Quad> {
    let Some(kind) = sim::tech::conveyor::conv_named(sim::item::name(id)) else { return Vec::new() };
    let cover = match sim::tech::item_data(tag) {
        Some(sim::tech::ItemData::Cover(c)) => reg().item(c),
        _ => None,
    };
    let k = Key {
        kind,
        placed: false,
        facing: N,
        dir: FLAT,
        active: false,
        walls: if kind == Conv::Splitter { [false, false] } else { [true, true] },
        dye: None,
        cover,
        panel_right: true,
        extract: (S, 0),
        bottom: None,
    };
    cached(k).as_ref().clone()
}
