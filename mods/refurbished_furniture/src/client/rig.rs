//! 家具正在做的动画、一直响着的声音、冒的烟：每个客户端刻把 48 格以内的家具看一遍。

use modapi::client::actions::ClientActions;
use modapi::client::client_frame::FrameAccess;
use modapi::client::particle::ParticleRandom;
use modapi::dir::*;
use modapi::combat::Blocks;
use modapi::{BlockId, DVec3, IVec3, Identifier};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::particle::Kinds;
use crate::home::*;
use crate::kitchen;
use crate::tv::CHANNELS;

/// 翻面要几刻。
const FLIP: u32 = 15;
/// 吊扇最快一刻转几度。
const SPIN: f32 = 50.0;
/// 多远以内的才管。
const FAR: f64 = 48.0;

#[derive(Default, Clone, Copy)]
struct Blades {
    speed: f32,
    turn: f32,
    last: f32,
}

/// 上一刻还响着的声音：名字、在哪、多响、音调。
type Hum = (String, DVec3, f32, f32);

pub struct Rig {
    /// (哪件, 第几个) → 翻了几刻。
    flips: HashMap<(IVec3, u8), u32>,
    /// 水龙头还流几刻。
    taps: HashMap<IVec3, u32>,
    fans: HashMap<IVec3, Blades>,
    /// 上一次看到的翻面、开水龙头的时刻：变了就是刚做的。
    seen: HashMap<IVec3, ([u64; 4], u64)>,
    hums: Vec<Hum>,
    random: ParticleRandom,
}

#[derive(Clone)]
pub struct SharedRig(Arc<Mutex<Rig>>);

impl Default for SharedRig {
    fn default() -> Self {
        let rig = Rig { flips: HashMap::new(), taps: HashMap::new(), fans: HashMap::new(), seen: HashMap::new(), hums: Vec::new(), random: ParticleRandom::new(0x5EED) };
        Self(Arc::new(Mutex::new(rig)))
    }
}

impl SharedRig {
    pub fn lock(&self) -> MutexGuard<'_, Rig> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Rig {
    /// 翻到哪了（0..1）。
    pub fn flipping(&self, p: IVec3, i: u8, pt: f32) -> Option<f32> {
        self.flips.get(&(p, i)).map(|&t| ((t as f32 + pt) / FLIP as f32).min(1.0))
    }

    /// 吊扇转到几度。
    pub fn turn(&self, p: IVec3, pt: f32) -> f32 {
        self.fans.get(&p).map_or(0.0, |b| b.last + (b.turn - b.last) * pt)
    }

    /// 报一遍还在响的声音，客户端每刻一次。
    pub fn hold(&self, out: &ClientActions) {
        for (name, pos, volume, pitch) in &self.hums {
            out.hold_sound_at("block", name.clone(), *pos, *volume, *pitch);
        }
    }

    pub fn quiet(&mut self) {
        self.hums.clear();
    }

    /// 走一刻。
    pub fn tick(&mut self, level: &dyn FrameAccess, ear: DVec3, kinds: Kinds, out: &ClientActions) {
        self.flips.retain(|&(p, _), t| {
            *t += 1;
            if *t >= FLIP {
                out.play_sound("block", &format!("{NS}block.frying_pan.place_ingredient"), Some(p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)), 1.0, 1.0);
            }
            *t < FLIP
        });
        self.hums.clear();
        let blocks = level.blocks();
        let get = |p: IVec3| -> BlockId { blocks.block(p.x, p.y, p.z) };
        let near = level.block_entities(ear, FAR, &|id| kind(id) != K::None);
        let random = &mut self.random;
        self.taps.retain(|&p, left| {
            let step = vec(facing_of(get(p))).as_dvec3() * 0.125;
            for _ in 0..5 {
                let (g, h) = (random.next_gaussian() * 0.03125, random.next_gaussian() * 0.03125);
                out.add_particle(kinds.tap, p.as_dvec3() + DVec3::new(0.5 + step.x + g, 1.125, 0.5 + step.z + h), DVec3::ZERO);
            }
            *left -= 1;
            *left > 0
        });
        self.fans.retain(|&p, _| kind(get(p)) == K::Fan);
        self.seen.retain(|p, _| near.iter().any(|n| n.0 == *p));
        for (p, id) in near {
            let Some(be) = level.block_entity(p) else { continue };
            let Some(h) = be.extra.get::<Home>() else { continue };
            let was = self.seen.insert(p, (h.flips, h.tap)).unwrap_or((h.flips, h.tap));
            for i in 0..4 {
                if was.0[i] != h.flips[i] {
                    self.flips.insert((p, i as u8), 0);
                }
            }
            if was.1 != h.tap {
                self.taps.insert(p, 4);
            }
            let c = p.as_dvec3() + CENTER;
            let d = c.distance_squared(ear);
            let hums = &mut self.hums;
            let mut hum = |name: &str, far: f64, pos: DVec3, volume: f32, pitch: f32| {
                if d < far * far && volume > 0.0 {
                    hums.push((format!("{NS}block.{name}"), pos, volume, pitch));
                }
            };
            match kind(id) {
                K::Fan => {
                    let on = on(id, "powered");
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
                        hum("ceiling_fan.spin", 4.0, c + DVec3::Y * 0.375, v, 0.5 + v);
                    }
                }
                K::Generator if h.powered => hum("electricity_generator.engine", 5.0, c, 1.0, 1.0),
                K::Recycle if h.working => hum("recycle_bin.engine", 5.0, c, 1.0, 1.0),
                K::Microwave if h.working => hum("microwave.fan", 3.5, c, 1.0, 1.0),
                K::Tv if on(id, "powered") => {
                    let (name, sound, _) = CHANNELS[h.channel as usize % CHANNELS.len()];
                    if !sound.is_empty() {
                        let low = matches!(name, "herobrine" | "black_noise");
                        hum(&format!("television.channel.{sound}"), 16.0, c + vec(front(id)).as_dvec3() * 0.375, 1.0, if low { 0.25 } else { 1.0 });
                    }
                }
                K::Pan if be.items[0].is_some() => {
                    let cooking = level.block_entity(p - IVec3::Y).and_then(|b| b.extra.get::<Home>()).is_some_and(|h| h.working);
                    if (cooking || h.turn) && !self.flips.contains_key(&(p, 0)) {
                        hum("frying_pan.sizzling", 8.0, c, 1.0, if h.turn { 0.8 } else { 1.0 });
                    }
                    if cooking {
                        let at = p.as_dvec3() + DVec3::new(0.35 + self.random.next_double() * 0.3, 0.15, 0.35 + self.random.next_double() * 0.3);
                        out.add_particle(kinds.oil, at, DVec3::new(0.0, -0.05, 0.0));
                        out.add_particle(kinds.steam, at, DVec3::Y * 0.01);
                    }
                }
                K::Grill => {
                    let food = |i: usize| be.items[kitchen::COALS + i].is_some();
                    let half = |i: usize| !h.cook[i].flipped && h.cook[i].time == h.cook[i].total;
                    let raw = |i: usize| h.cook[i].time < h.cook[i].total;
                    let hot = h.energy > 0;
                    if hot && (0..4).any(|i| food(i) && (raw(i) || half(i))) {
                        let at = p.as_dvec3() + DVec3::new(0.2 + self.random.next_double() * 0.6, 0.85, 0.2 + self.random.next_double() * 0.6);
                        out.add_particle(kinds.flame, at, DVec3::ZERO);
                    }
                    for i in (0..4).filter(|&i| food(i)) {
                        let at = kitchen::spot(p, i);
                        if hot && (raw(i) || half(i)) && !self.flips.contains_key(&(p, i as u8)) {
                            hum("frying_pan.sizzling", 8.0, at, 1.0, if half(i) { 0.8 } else { 1.0 });
                        }
                        if half(i) && self.random.next_float() < 0.1 {
                            for _ in 0..4 {
                                out.add_particle(kinds.smoke, at, DVec3::ZERO);
                            }
                        }
                        if hot && raw(i) {
                            out.add_particle(kinds.steam, at, DVec3::Y * 0.01);
                        }
                    }
                }
                K::Toaster if on(id, "powered") => {
                    let up = 0.1 * self.random.next_double();
                    out.add_particle(kinds.smoke, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), DVec3::Y * up);
                }
                _ => {}
            }
        }
    }
}

/// 名字都是写死的。
pub fn id(name: &str) -> Identifier {
    Identifier::parse(name).unwrap_or_else(|e| panic!("“{name}” 不是合法的 id：{}", e.0))
}
