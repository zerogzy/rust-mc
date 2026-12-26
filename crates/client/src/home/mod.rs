//! 重制版家具模组的客户端部分：动画、一直响着的声音、冒的烟（这个文件），画在方块上的东西（draw.rs），
//! 扳手看到的电线（wires.rs），自己的界面（机器 panel.rs，整页的 page.rs、computer.rs）。

pub mod cc;
pub mod circuit;
pub mod mif;
pub mod computer;
pub mod derrick;
pub mod refining;
pub mod draw;
pub mod ie;
pub mod mek;
pub mod iecfg;
pub mod note;
pub mod paddle;
pub mod page;
pub mod panel;
pub mod text;
pub mod wires;

use glam::{DVec3, IVec3};
use sim::furniture::{CHANNELS, front, kitchen};
use sim::item::Stack;
use sim::furniture::power::Homes;
use sim::level::{Kind as K, kind};
use sim::place::{facing_of, vec};
use std::collections::HashMap;
use world::BlockId;
use world::blocks::reg;

use crate::entities::{Kind, World};
use crate::replica::block_entity::BlockEntities;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::options::SND_BLOCK;
use crate::sound::Sounds;

pub use game::ui::Do;

/// 从开游戏到现在的毫秒数（界面上的动画用）。
pub fn millis() -> u64 {
    static T: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    T.elapsed().as_millis() as u64
}

pub fn inside(r: [f32; 4], at: [f32; 2]) -> bool {
    at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]
}

/// 模组的小图标（10 × 10）。
pub fn icon(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, [u, v]: [f32; 2]) {
    if let Some(r) = g.tex("furniture/gui/icons") {
        cv.blit_sub(r, x, y, 10.0, 10.0, u, v, 10.0, 10.0, 0xFFFF_FFFF);
    }
}

/// 说明文字：包裹是谁寄的、写了什么；电器要接电。
pub fn lines(g: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    if s.name() == "package" {
        let (sender, note) = sim::furniture::bench::package_note(s);
        if !sender.is_empty() {
            out.push((g.fill("furniture.package_sent_by", &[sender]), 0xFF55_FFFF));
        }
        // 这里量不了字宽，按 20 个字一行
        for l in note.lines() {
            let l: Vec<char> = l.chars().collect();
            out.extend(l.chunks(20).map(|c| (c.iter().collect(), 0xFFAA_AAAA)));
        }
        out.push((g.tr("furniture.package_open"), 0xFFFF_FF55));
    } else if s.id < world::blocks::ITEM_BASE && sim::furniture::node(kind(s.id)) == 1 {
        out.push((g.fill("furniture.requires_power", &[&g.tr("furniture.electricity_generator")]), 0xFFAA_AAAA));
    }
}

/// 画过的门垫：图标上直接画那幅画。
pub fn mat(cv: &mut Canvas, tag: u32, x: f32, y: f32) {
    use sim::furniture::{MAT_COLORS, MAT_W, mat_image};
    for (i, c) in mat_image(tag).into_iter().enumerate().filter(|c| c.1 > 0) {
        let (px, py) = (x + 1.0 + (i % MAT_W) as f32, y + 3.0 + (i / MAT_W) as f32);
        cv.fill(px, py, px + 1.0, py + 1.0, 0xFF00_0000 | MAT_COLORS[c as usize & 15]);
    }
}

/// 翻面要几刻。
pub const FLIP: u32 = 15;
/// 冲走一个掉落物要几刻。
pub const FLUSH: u32 = 40;
/// 吊扇最快一刻转几度。
const SPIN: f32 = 50.0;

#[derive(Default, Clone, Copy)]
pub struct Blades {
    speed: f32,
    pub turn: f32,
    pub last: f32,
}

#[derive(Clone, Copy)]
pub struct Flushed {
    pub pos: DVec3,
    pub stack: Stack,
    pub age: u32,
}

/// 家具正在做的动画。
#[derive(Default)]
pub struct Rig {
    /// (哪件, 第几个) → 翻了几刻。
    pub flips: HashMap<(IVec3, u8), u32>,
    taps: HashMap<IVec3, u32>,
    pub fans: HashMap<IVec3, Blades>,
    pub flushed: Vec<Flushed>,
}

fn lit(id: BlockId, what: &str) -> bool {
    reg().is(id, what, "true")
}

/// 一件家具一种声音的编号（Sounds::hold）。
fn key(p: IVec3, i: u64) -> u64 {
    let h = (p.x as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.z as u32 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (p.y as u32 as u64).wrapping_mul(0x1656_67B1_9E37_79F9) ^ i;
    h | 1 << 63
}

impl Rig {
    pub fn flip(&mut self, p: IVec3, i: u8) {
        self.flips.insert((p, i), 0);
    }

    pub fn tap(&mut self, p: IVec3) {
        self.taps.insert(p, 4);
    }

    /// 翻到哪了（0..1）。
    pub fn flipping(&self, p: IVec3, i: u8, pt: f32) -> Option<f32> {
        self.flips.get(&(p, i)).map(|&t| ((t as f32 + pt) / FLIP as f32).min(1.0))
    }

    pub fn tick(&mut self, seen: &BlockEntities, get: impl Fn(IVec3) -> BlockId, ear: DVec3, out: &mut World, snd: &mut Sounds) {
        self.flips.retain(|&(p, _), t| {
            *t += 1;
            if *t >= FLIP {
                snd.play(SND_BLOCK, "furniture.block.frying_pan.place_ingredient", Some((p.as_vec3()) + glam::Vec3::new(0.5, 0.0, 0.5)), 1.0, 1.0);
            }
            *t < FLIP
        });
        self.flushed.retain_mut(|f| {
            f.age += 1;
            f.age < FLUSH
        });
        self.taps.retain(|&p, left| {
            let step = vec(facing_of(get(p))).as_dvec3() * 0.125;
            for _ in 0..5 {
                let g = out.rng.normal() * 0.03125;
                let h = out.rng.normal() * 0.03125;
                let at = p.as_dvec3() + DVec3::new(0.5 + step.x + g, 1.125, 0.5 + step.z + h);
                let mut s = out.make(Kind::Splash, at, DVec3::ZERO, [1.0; 3]);
                s.delta = DVec3::new(s.delta.x * 3.0, -0.1, s.delta.z * 3.0);
                out.add(s);
            }
            *left -= 1;
            *left > 0
        });
        self.fans.retain(|&p, _| kind(get(p)) == K::Fan);
        for (p, be) in seen.iter() {
            let Some(h) = be.home.as_deref() else { continue };
            let c = p.as_dvec3() + 0.5;
            let d = c.distance_squared(ear);
            if d > 48.0 * 48.0 {
                continue;
            }
            let id = get(p);
            let mut hum = |i: u64, name: &str, far: f64, pos: DVec3, volume: f32, pitch: f32| {
                if d < far * far && volume > 0.0 {
                    snd.hold(key(p, i), SND_BLOCK, &format!("furniture.block.{name}"), Some(pos.as_vec3()), volume, pitch);
                }
            };
            match kind(id) {
                K::Fan => {
                    let on = lit(id, "powered");
                    // 刚走近、刚加载的：已经在转了
                    let b = self.fans.entry(p).or_insert(Blades { speed: if on { SPIN } else { 0.0 }, ..Default::default() });
                    b.last = b.turn;
                    if on {
                        b.speed = (b.speed + 1.25).min(SPIN);
                    }
                    b.speed *= 0.98;
                    b.turn += b.speed;
                    if b.turn > 360.0 {
                        (b.turn, b.last) = (b.turn - 360.0, b.last - 360.0);
                    }
                    let v = b.speed / SPIN;
                    if b.speed > 5.0 {
                        hum(0, "ceiling_fan.spin", 4.0, c + DVec3::Y * 0.375, v, 0.5 + v);
                    }
                }
                K::Generator if h.powered => hum(0, "electricity_generator.engine", 5.0, c, 1.0, 1.0),
                K::Recycle if h.working => hum(0, "recycle_bin.engine", 5.0, c, 1.0, 1.0),
                K::Microwave if h.working => hum(0, "microwave.fan", 3.5, c, 1.0, 1.0),
                K::Tv if lit(id, "powered") => {
                    let (name, sound, _) = CHANNELS[h.channel as usize % CHANNELS.len()];
                    if !sound.is_empty() {
                        let low = matches!(name, "herobrine" | "black_noise");
                        hum(h.channel as u64, &format!("television.channel.{sound}"), 16.0, c + vec(front(id)).as_dvec3() * 0.375, 1.0, if low { 0.25 } else { 1.0 });
                    }
                }
                K::Pan if be.items[0].is_some() => {
                    let cooking = seen.home(p - IVec3::Y).is_some_and(|h| h.working);
                    if (cooking || h.turn) && !self.flips.contains_key(&(p, 0)) {
                        hum(0, "frying_pan.sizzling", 8.0, c, 1.0, if h.turn { 0.8 } else { 1.0 });
                    }
                    if cooking {
                        let at = p.as_dvec3() + DVec3::new(0.35 + out.rng.d() * 0.3, 0.15, 0.35 + out.rng.d() * 0.3);
                        let mut oil = out.make(Kind::Dust, at, DVec3::new(0.0, -0.05, 0.0), [0.882, 0.659, 0.012]);
                        (oil.size, oil.lifetime) = (oil.size * 0.25, (oil.lifetime / 4).max(1));
                        out.add(oil);
                        out.spark(Kind::Steam, at, DVec3::Y * 0.01, [1.0; 3]);
                    }
                }
                K::Grill => {
                    let food = |i: usize| be.items[kitchen::COALS + i].is_some();
                    let half = |i: usize| !h.cook[i].flipped && h.cook[i].time == h.cook[i].total;
                    let raw = |i: usize| h.cook[i].time < h.cook[i].total;
                    if h.energy > 0 && (0..4).any(|i| food(i) && (raw(i) || half(i))) {
                        let at = p.as_dvec3() + DVec3::new(0.2 + out.rng.d() * 0.6, 0.85, 0.2 + out.rng.d() * 0.6);
                        out.spark(Kind::Flame, at, DVec3::ZERO, [1.0; 3]);
                    }
                    for i in (0..4).filter(|&i| food(i)) {
                        let at = kitchen::spot(p, i);
                        if h.energy > 0 && (raw(i) || half(i)) && !self.flips.contains_key(&(p, i as u8)) {
                            hum(i as u64, "frying_pan.sizzling", 8.0, at, 1.0, if half(i) { 0.8 } else { 1.0 });
                        }
                        if half(i) && out.rng.f() < 0.1 {
                            out.puff("smoke", at, DVec3::ZERO, 4);
                        }
                        if h.energy > 0 && raw(i) {
                            out.spark(Kind::Steam, at, DVec3::Y * 0.01, [1.0; 3]);
                        }
                    }
                }
                K::Toaster if lit(id, "powered") => {
                    let up = 0.1 * out.rng.d();
                    out.spark(Kind::Smoke, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), DVec3::Y * up, [0.2; 3]);
                }
                _ => {}
            }
        }
    }
}
