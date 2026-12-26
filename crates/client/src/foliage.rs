//! 花草树叶的活动：风、踩倒的草、堆在地上的落叶。草叶怎么摆在显卡上算（gfx/shaders/foliage.inc）。
//! 默认都不开，模组用 [`modapi::client::foliage::FoliageLook`] 打开（openspec 变更 trees-mod）；原版的落叶在 `leaf_fall.rs`。

use std::collections::HashMap;
use std::sync::Arc;

use glam::{DVec3, IVec3, Mat3, Vec2, Vec3};
use sim::collide::Blocks;
use sim::timber::Timber;
use world::blocks::reg;
use world::visual::{Look, visuals};
use world::{AIR, BlockId};

use crate::blockitem::{self, Verts};
use crate::entities::SPRITES;
use crate::game::drops::Rng;

/// 阵风有多大 0..1（和 foliage.inc 的 wave 同一个式子，草弯下去的时候落叶也被吹走）。
pub fn gust(x: f64, z: f64, t: f32) -> f32 {
    let (x, z) = (x as f32, z as f32);
    0.5 + 0.5 * (x * 0.11 + z * 0.07 - t * 1.1 + (z * 0.05 + t * 0.3).sin() * 1.5).sin()
}

const N: i32 = gfx::TREAD as i32;

/// 玩家和动物踩过的草：半格一个点，环形存放，跟着相机走。没人踩过的点不花时间。
pub struct Tread {
    /// 往哪边倒、多狠、这一帧要压到多狠。
    cells: Vec<(Vec2, f32, f32)>,
    live: Vec<u32>,
    packed: Vec<u32>,
}

impl Default for Tread {
    fn default() -> Self {
        Self { cells: vec![(Vec2::ZERO, 0.0, 0.0); (N * N) as usize], live: Vec::new(), packed: vec![0; (N * N) as usize] }
    }
}

impl Tread {
    /// 一个站在 pos、半径 r 的东西。
    pub fn press(&mut self, cam: DVec3, pos: DVec3, r: f32) {
        if (pos - cam).abs().max_element() > 28.0 {
            return;
        }
        let reach = r + 0.35;
        let (lo, hi) = ((pos - reach as f64) * 2.0, (pos + reach as f64) * 2.0);
        for z in lo.z.floor() as i32..=hi.z.floor() as i32 {
            for x in lo.x.floor() as i32..=hi.x.floor() as i32 {
                let d = Vec2::new((x as f64 * 0.5 + 0.25 - pos.x) as f32, (z as f64 * 0.5 + 0.25 - pos.z) as f32);
                let k = ((reach - d.length()) / 0.35).clamp(0.0, 1.0);
                if k == 0.0 {
                    continue;
                }
                let i = (z & N - 1) * N + (x & N - 1);
                let c = &mut self.cells[i as usize];
                if c.1 == 0.0 && c.2 == 0.0 {
                    self.live.push(i as u32);
                }
                if k > c.2 {
                    (c.0, c.2) = (c.0.lerp(d.normalize_or(Vec2::X), if c.1 < 0.1 { 1.0 } else { 0.2 }), k);
                }
            }
        }
    }

    /// 压下去很快，没人了慢慢站起来（约 4 秒）。返回给显卡的图，空 = 没有。
    pub fn update(&mut self, dt: f32) -> Vec<u32> {
        let (cells, packed) = (&mut self.cells, &mut self.packed);
        self.live.retain(|&i| {
            let (dir, k, to) = &mut cells[i as usize];
            *k = if *to > *k { *k + (*to - *k) * (dt * 14.0).min(1.0) } else { *k - dt * (0.08 + *k * 0.45) };
            *to = 0.0;
            let gone = *k <= 0.0;
            if gone {
                *k = 0.0;
            }
            let b = |v: f32| (v * 127.0) as i8 as u8 as u32;
            packed[i as usize] = b(dir.x) | b(dir.y) << 8 | ((*k * 255.0) as u32) << 16;
            !gone
        });
        if self.live.is_empty() { Vec::new() } else { packed.clone() }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum On {
    Air,
    Ground,
    Water,
}

struct Leaf {
    pos: DVec3,
    old: DVec3,
    vel: Vec3,
    on: On,
    age: u32,
    life: u32,
    /// 贴图层和占多大。
    sprite: (u32, [f32; 2]),
    color: [f32; 3],
    size: f32,
    roll: f32,
    spin: f32,
}

/// 落叶：飘下来，落在地上堆着、漂在水上，大风来了又吹走。最多 MAX 片，满了收走最早落地的。
#[derive(Default)]
pub struct Leaves {
    list: Vec<Leaf>,
    walker: DVec3,
}

const MAX: usize = 400;
const FAR: f64 = 48.0;

/// 随便挑一张这种落叶的贴图。kind：0 染色的 1 樱花 2 苍白橡木 3 红杨 4 橙杨 5 黄杨。
pub fn leaf_sprite(r: &mut Rng, kind: u8) -> Option<(u32, [f32; 2])> {
    let name = match kind {
        0..=2 => format!("particle/{}_{}", ["leaf", "cherry", "pale_oak"][kind as usize], (r.f() * 12.0) as u32),
        k => format!("particle/{}_poplar_{}", ["red", "orange", "yellow"][k as usize - 3], (r.f() * 4.0) as u32 + 1),
    };
    SPRITES.get()?.get(&name).copied()
}

impl Leaves {
    /// kind 同 [`leaf_sprite`]。
    pub fn shed(&mut self, r: &mut Rng, pos: DVec3, kind: u8, color: [f32; 3]) {
        let Some(sprite) = leaf_sprite(r, kind) else { return };
        if self.list.len() >= MAX {
            let Some(i) = self.list.iter().position(|l| l.on != On::Air) else { return };
            self.list.remove(i);
        }
        let k = if kind == 1 { 1.0 } else { 1.7 };
        self.list.push(Leaf {
            pos,
            old: pos,
            vel: Vec3::ZERO,
            on: On::Air,
            age: 0,
            life: 1000 + (r.f() * 1200.0) as u32,
            sprite,
            color,
            size: if r.f() < 0.5 { 0.05 } else { 0.07 } * k,
            roll: r.f() * std::f32::consts::TAU,
            spin: (r.f() - 0.5) * 0.12,
        });
    }

    pub fn tick(&mut self, w: &impl Blocks, r: &mut Rng, player: DVec3, [time, force]: [f32; 2]) {
        let run = ((player - self.walker).length() as f32).min(1.0);
        self.walker = player;
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        self.list.retain_mut(|l| {
            l.old = l.pos;
            l.age += 1;
            if l.age >= l.life || (l.pos - player).abs().max_element() > FAR {
                return false;
            }
            let g = gust(l.pos.x, l.pos.z, time) * force;
            let cell = l.pos.floor().as_ivec3();
            if l.on != On::Air {
                // 大风掀起来，或者有人跑过带起来
                let kick = if run > 0.15 && (l.pos - player).length_squared() < 1.2 { run } else { 0.0 };
                if r.f() < (g - 0.75) * 0.02 + kick * 0.25 {
                    l.vel = Vec3::new((r.f() - 0.5) * 0.1, 0.06 + r.f() * 0.08 + kick * 0.1, (r.f() - 0.5) * 0.1);
                    l.on = On::Air;
                } else if l.on == On::Ground {
                    // 底下的方块没了就接着掉
                    if (l.age + (l.roll * 10.0) as u32) % 16 == 0 && top(get((l.pos - DVec3::Y * 0.05).floor().as_ivec3()), l.pos - DVec3::Y * 0.05).is_none() {
                        l.on = On::Air;
                    }
                    return true;
                }
            }
            if l.on == On::Water {
                let below = (l.pos - DVec3::Y * 0.03).floor().as_ivec3();
                if sim::fluid::fluid_of(get(below)).is_none() {
                    l.on = On::Air;
                    return true;
                }
                let v = sim::fluid::flow(&get, below).as_vec3() * 0.04 + Vec3::new(0.8, 0.0, 0.6) * (0.004 + g * 0.012);
                l.vel = l.vel.lerp(v, 0.1);
                let to = l.pos + l.vel.with_y(0.0).as_dvec3();
                if top(get(to.floor().as_ivec3()), to).is_none() {
                    l.pos = to;
                }
                l.pos.y = below.y as f64 + sim::fluid::height(&get, below) as f64 + 0.01;
                l.roll += l.spin * 0.1;
                return true;
            }
            // 飘：往下慢慢落，左右晃，跟着风走
            let a = l.age as f32 * 0.16 + l.roll;
            let want = Vec3::new(0.8 * g * 0.16 + a.sin() * 0.035, -0.045 - (a * 1.7).sin() * 0.015, 0.6 * g * 0.16 + (a * 0.8).cos() * 0.035);
            l.vel = l.vel.lerp(want, 0.09);
            let step = l.vel.as_dvec3();
            let side = l.pos + step.with_y(0.0);
            if top(get(side.floor().as_ivec3()), side).is_none() {
                l.pos = side;
            } else {
                (l.vel.x, l.vel.z) = (0.0, 0.0);
            }
            let to = l.pos + step.with_y(step.y);
            let at = to.floor().as_ivec3();
            let id = get(at);
            if let Some(h) = top(id, to) {
                if step.y < 0.0 {
                    l.pos.y = h + 0.005 + (l.spin.abs() as f64) * 0.05;
                    l.on = On::Ground;
                }
                l.vel = Vec3::ZERO;
                return true;
            }
            l.pos.y = to.y;
            if let Some(f) = sim::fluid::fluid_of(id) {
                let h = at.y as f64 + sim::fluid::height(&get, at) as f64;
                if to.y < h {
                    if f.lava() {
                        return false;
                    }
                    l.pos.y = h + 0.01;
                    l.on = On::Water;
                }
            }
            if at.y < cell.y - 2 {
                return false;
            }
            l.roll += l.spin;
            true
        });
    }

    pub fn emit(&self, out: &mut Verts, cam: DVec3, pt: f32, cam_q: glam::Quat, light: impl Fn(DVec3) -> [f32; 2]) {
        for l in &self.list {
            let c = (l.old.lerp(l.pos, pt as f64) - cam).as_vec3();
            let l2 = light(l.pos);
            // 快没了就缩小
            let size = l.size * ((l.life - l.age) as f32 / 40.0).min(1.0);
            let (sin, cos) = (l.roll + if l.on == On::Air { l.spin * pt } else { 0.0 }).sin_cos();
            let flat = l.on != On::Air;
            let corner = |x: f32, y: f32| {
                let (x, y) = ((x * cos - y * sin) * size, (x * sin + y * cos) * size);
                c + if flat { Vec3::new(x, 0.0, -y) } else { cam_q * Vec3::new(x, y, 0.0) }
            };
            let n = if flat { Vec3::Y } else { cam_q * Vec3::Z }.to_array();
            let ([tex, layer], [u, v]) = (blockitem::tex_info(l.sprite.0), l.sprite.1);
            let vert = |p: Vec3, uv: [f32; 2]| gfx::EntityVertex { pos: p.to_array(), uv, normal: n, color: [l.color[0], l.color[1], l.color[2], 1.0], light: l2, info: [tex, layer, 2, 0] };
            let q = [vert(corner(1.0, -1.0), [0.0, v]), vert(corner(1.0, 1.0), [0.0, 0.0]), vert(corner(-1.0, 1.0), [u, 0.0]), vert(corner(-1.0, -1.0), [u, v])];
            out.solid.extend([0, 1, 2, 2, 3, 0].map(|i| q[i]));
        }
    }
}

/// p 在这个方块的碰撞箱里吗；在的话返回那个箱子的顶。
fn top(id: BlockId, p: DVec3) -> Option<f64> {
    if id == AIR {
        return None;
    }
    let f = p - p.floor();
    let inside = |b: &&[f32; 6]| (0..3).all(|a| f[a] >= b[a] as f64 - 1e-6 && f[a] < b[a + 3] as f64);
    reg().collision(id).iter().find(inside).map(|b| p.y.floor() + b[4] as f64)
}

/// 这里的树叶是什么颜色。map = 气候颜色图。
pub fn leaf_color(map: &Option<Arc<gfx::ClimateMap>>, id: BlockId, p: DVec3) -> [f32; 3] {
    let v = visuals();
    let local = |t: u32| map.as_ref().filter(|_| t >> 24 & 3 != 0).and_then(|m| m.at((t >> 24 & 3) as usize - 1, p.x, p.z));
    let plain = v.particle[id as usize].1;
    local(v.leaf_tint(id)).unwrap_or([0, 8, 16].map(|s| (plain >> s & 255) as f32 / 255.0))
}

/// 正在倒的树：一棵树的面只拼一次，之后每帧只转。
#[derive(Default)]
pub struct Fells(HashMap<u32, Vec<gfx::EntityVertex>>);

impl Fells {
    fn build(t: &Timber, map: &Option<Arc<gfx::ClimateMap>>) -> Vec<gfx::EntityVertex> {
        let v = visuals();
        let at: HashMap<IVec3, BlockId> = t.cells.iter().copied().collect();
        let mut out = Vec::new();
        for (i, &(c, id)) in t.cells.iter().enumerate() {
            let nb: [BlockId; 6] = std::array::from_fn(|d| at.get(&(c + IVec3::from(world::blocks::DIR_VEC[d]))).copied().unwrap_or(AIR));
            let mut put = |q: &world::visual::Quad, pos: [[f32; 3]; 4], uv: [[f32; 2]; 4], [r, g, b]: [f32; 3]| {
                let [tex, layer] = blockitem::tex_info(q.layer);
                let n = Vec3::from(q.shade_normal()).normalize_or_zero().to_array();
                for k in [0, 1, 2, 2, 3, 0] {
                    let p = Vec3::from(pos[k]) + c.as_vec3() - t.hinge.as_vec3();
                    out.push(gfx::EntityVertex { pos: p.to_array(), uv: uv[k], normal: n, color: [r, g, b, 1.0], light: [1.0, 0.0], info: [tex, layer, 3, 0] });
                }
            };
            if i < t.branches {
                let b = world::branch::of(id).unwrap();
                world::branch::mesh(b, nb, nb.map(|n| n != AIR && world::branch::of(n).is_none()), v.branches, |q| put(&v.quads[q as usize], v.quads[q as usize].pos, v.quads[q as usize].uv, [1.0; 3]), |_| {});
                continue;
            }
            let color = leaf_color(map, id, t.pos);
            let open = |d: &usize| reg().block(nb[*d]).class != reg().block(id).class;
            if let (Look::Cube(_), Some(look)) = (v.look(id), v.item(reg().block(id).base)) {
                for q in blockitem::quads(look).filter(|q| open(&((q.flags & 7) as usize))) {
                    put(q, q.pos, q.uv, color);
                }
            }
            // 支出来的叶片：这边的着色器不剪毛边，缩到一格大
            let cards = v.cards[reg().state(id).block as usize];
            let card = world::visual::CARD as usize;
            for d in (0..6).filter(|d| cards != u32::MAX && open(d)) {
                for q in &v.quads[(cards as usize + (d * 4 + (i + d) % 4) * card)..][..card] {
                    let pos = q.pos.map(|p| (Vec3::splat(0.5) + (Vec3::from(p) - 0.5) * 0.8).to_array());
                    put(q, pos, q.uv.map(|u| u.map(|a| if a < 0.0 { 0.0 } else { 1.0 })), color);
                }
            }
        }
        out
    }

    pub fn emit(&mut self, out: &mut Verts, list: &[Timber], cam: DVec3, pt: f32, map: &Option<Arc<gfx::ClimateMap>>, light: impl Fn(DVec3) -> [f32; 2]) {
        self.0.retain(|id, _| list.iter().any(|t| t.id == *id));
        for t in list {
            let m = self.0.entry(t.id).or_insert_with(|| Self::build(t, map));
            let (pos, q) = t.pose(pt as f64);
            let turn = Mat3::from_quat(q.as_quat());
            let at = (pos - cam).as_vec3();
            let up = q * DVec3::Y;
            // 沿着树干取最亮的：底下那段常常贴着地
            let l = (1..5).map(|k| light(pos + up * (k as f64 * 2.0) + DVec3::Y * 0.5)).fold([0.0f32; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])]);
            out.solid.extend(m.iter().map(|v| gfx::EntityVertex { pos: (at + turn * Vec3::from(v.pos)).to_array(), normal: (turn * Vec3::from(v.normal)).to_array(), light: l, ..*v }));
        }
    }
}
