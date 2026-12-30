//! 附魔踩方块、每刻的效果里要改世界的几种（openspec 变更 enchantment-effects design.md D8），照原版 26.3
//! `effects/ReplaceDisk`、`SpawnParticlesEffect`、`PlaySoundEffect`、`levelgen/blockpredicates/*`。

use super::effect::Random;
use super::ench::Leveled;
use super::predicate::BlockTest;
use super::read::{P, R, float, id, list, map, need, opt, string, unknown};
use crate::commands::full_id;
use crate::commands::nbt::{Compound, Tag};
use crate::place::Edits;
use crate::particle::ParticleCmd;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::blocks::reg;
use world::{BlockId, Identifier};

/// `BlockPredicate`
enum Test {
    All(Vec<Test>),
    Any(Vec<Test>),
    Not(Box<Test>),
    Always,
    Block(IVec3, BlockTest),
    /// 静止的和流动的分开认。
    Fluid(IVec3, Vec<BlockId>, bool),
    Replaceable(IVec3),
    /// 没有挡着放方块的实体。
    Unobstructed(IVec3),
}

impl Test {
    fn has(&self, e: &Edits, p: IVec3) -> bool {
        match self {
            Test::All(l) => l.iter().all(|t| t.has(e, p)),
            Test::Any(l) => l.iter().any(|t| t.has(e, p)),
            Test::Not(t) => !t.has(e, p),
            Test::Always => true,
            Test::Block(o, t) => t.state(e.get(p + *o)),
            Test::Fluid(o, kinds, source) => crate::fluid::fluid_of(e.get(p + *o)).is_some_and(|f| f.source == *source && kinds.iter().any(|k| reg().state(*k).liquid == f.kind)),
            Test::Replaceable(o) => reg().state(e.get(p + *o)).flag(world::blocks::flag::REPLACEABLE),
            Test::Unobstructed(o) => {
                let min = (p + *o).as_dvec3();
                let cell = crate::Aabb { min, max: min + 1.0 };
                // 点着的 TNT、正在掉的方块也挡着（`Entity.blocksBuilding`）
                let loose = e.lv.tnt.iter().map(|t| t.pos).chain(e.lv.falling.iter().map(|f| f.pos));
                !e.lv.bodies.iter().any(|b| b.living && b.bbox.intersects(&cell)) && !loose.map(|at| crate::Aabb::at_feet(at, 0.98, 0.98)).any(|b| b.intersects(&cell))
            }
        }
    }
}

/// 半径、往下的高度最多多少格。
const MAX: i32 = 64;

/// `ReplaceDisk`：脚边一圈方块换掉。
pub struct Disk {
    radius: Leveled,
    height: Leveled,
    offset: IVec3,
    test: Option<Test>,
    to: BlockId,
}

impl Disk {
    pub fn apply(&self, level: i32, e: &mut Edits, at: DVec3) {
        let c = at.floor().as_ivec3() + self.offset;
        // 原版不限，数据包写几万会卡死服务器
        let (r, h) = (((self.radius)(level) as i32).min(MAX), ((self.height)(level) as i32).max(-MAX));
        // BlockPos.betweenClosed：x 最快，再 y，再 z
        for z in -r..=r {
            for y in (h - 1).min(0)..=0 {
                for x in -r..=r {
                    let p = c + IVec3::new(x, y, z);
                    let (dx, dz) = (p.x as f64 + 0.5 - at.x, p.z as f64 + 0.5 - at.z);
                    if dx * dx + dz * dz < (r * r) as f64 && self.test.as_ref().is_none_or(|t| t.has(e, p)) {
                        e.set(p, self.to);
                    }
                }
            }
        }
    }
}

/// `FloatProvider` 里的常数和均匀分布。
#[derive(Clone, Copy)]
struct Float {
    min: f32,
    max: f32,
}

impl Float {
    fn read(p: &P, t: &Tag) -> R<Option<Self>> {
        let Tag::Compound(c) = t else {
            let v = float(t)?;
            return Ok(Some(Float { min: v, max: v }));
        };
        Ok(match p.kind(c, "type")?.as_str() {
            "constant" => {
                let v = float(need(c, "value")?)?;
                Some(Float { min: v, max: v })
            }
            "uniform" => Some(Float { min: float(need(c, "min_inclusive")?)?, max: float(need(c, "max_exclusive")?)? }),
            _ => None,
        })
    }

    fn roll(self, random: Random) -> f32 {
        if self.min == self.max { self.min } else { self.min + random() * (self.max - self.min) }
    }
}

/// `SpawnParticlesEffect`；[横着, 竖着]。
pub struct Sparks {
    particle: Identifier,
    /// (在身子的盒子里随便挑, 再挪多少, 盒子放大几倍)
    place: [(bool, f32, f32); 2],
    /// (乘走的速度, 再加)
    velocity: [(f32, Float); 2],
    speed: Float,
}

impl Sparks {
    /// `size` 是身子的宽和高。
    pub fn cmd(&self, at: DVec3, size: [f64; 2], motion: DVec3, random: Random) -> ParticleCmd {
        let mut place = |k: usize, pos: f64, center: f64| {
            let (inside, offset, scale) = self.place[k];
            (if inside { center + (random() as f64 - 0.5) * size[k] * scale as f64 } else { pos }) + offset as f64
        };
        let pos = DVec3::new(place(0, at.x, at.x), place(1, at.y, at.y + size[1] / 2.0), place(0, at.z, at.z));
        let mut velocity = |k: usize, v: f64| v * self.velocity[k].0 as f64 + self.velocity[k].1.roll(random) as f64;
        let dist = DVec3::new(velocity(0, motion.x), velocity(1, motion.y), velocity(0, motion.z));
        ParticleCmd { particle: self.particle, color: None, scale: 1.0, thing: None, pos, count: 0, dist, speed: self.speed.roll(random) as f64 }
    }
}

/// `PlaySoundEffect`：每级一种声音，级数不够的用最后一种。
pub struct Noise {
    sounds: Vec<String>,
    volume: Float,
    pitch: Float,
}

impl Noise {
    #[cfg(test)]
    pub fn silent() -> Self {
        let zero = Float { min: 0.0, max: 0.0 };
        Noise { sounds: vec![String::new()], volume: zero, pitch: zero }
    }

    /// (声音, 音量, 音高)
    pub fn roll(&self, level: i32, random: Random) -> (&str, f32, f32) {
        let k = (level - 1).clamp(0, self.sounds.len() as i32 - 1) as usize;
        (&self.sounds[k], self.volume.roll(random), self.pitch.roll(random))
    }
}

impl P<'_> {
    /// 引擎做不了的写法是 None。
    pub(super) fn disk(&self, c: &Compound) -> R<Option<Arc<Disk>>> {
        let (radius, height) = (self.leveled(need(c, "radius")?)?, self.leveled(need(c, "height")?)?);
        let offset = opt(c, "offset", offset)?.unwrap_or_default();
        let test = match c.get("predicate") {
            Some(t) => match self.world_test(t)? {
                None => return Ok(None),
                t => t,
            },
            None => None,
        };
        let b = map(need(c, "block_state")?)?;
        // 直接写方块，或者 `simple_state_provider`
        let b = match b.get("type").map(string).transpose()?.as_deref().map(full_id).as_deref() {
            None => b,
            Some("minecraft:simple_state_provider") => map(need(b, "state")?)?,
            Some(_) => return Ok(None),
        };
        let name = id(b.get("id").or_else(|| b.get("Name")).ok_or("No key id")?)?;
        let Some(mut to) = reg().default_of(&name) else { return Ok(None) };
        if let Some(t) = b.get("properties").or_else(|| b.get("Properties")) {
            for (k, v) in map(t)? {
                to = reg().with(to, k, &string(v)?);
            }
        }
        Ok(Some(Arc::new(Disk { radius, height, offset, test, to })))
    }

    fn world_test(&self, t: &Tag) -> R<Option<Test>> {
        let c = map(t)?;
        let at = opt(c, "offset", offset)?.unwrap_or_default();
        let all = |k: &str| -> R<Option<Vec<Test>>> { list(need(c, k)?)?.iter().map(|t| self.world_test(t)).collect() };
        let blocks = |t: &Tag| self.block_test(&Tag::Compound([("blocks".to_string(), t.clone())].into_iter().collect()));
        Ok(match self.kind(c, "type")?.as_str() {
            "all_of" => all("predicates")?.map(Test::All),
            "any_of" => all("predicates")?.map(Test::Any),
            "not" => self.world_test(need(c, "predicate")?)?.map(|t| Test::Not(Box::new(t))),
            "true" => Some(Test::Always),
            "matching_blocks" => Some(Test::Block(at, blocks(need(c, "blocks")?)?)),
            "matching_block_tag" => Some(Test::Block(at, blocks(&Tag::String(format!("#{}", string(need(c, "tag")?)?)))?)),
            "matching_fluids" => match need(c, "fluids")? {
                Tag::String(s) => {
                    let name = full_id(s);
                    let (name, source) = name.strip_prefix("minecraft:flowing_").map_or((name.to_string(), true), |n| (format!("minecraft:{n}"), false));
                    reg().default_of(&name).map(|b| Test::Fluid(at, vec![b], source))
                }
                _ => None,
            },
            "replaceable" => Some(Test::Replaceable(at)),
            "unobstructed" => Some(Test::Unobstructed(at)),
            "solid" | "has_sturdy_face" | "would_survive" | "inside_world_bounds" => None,
            k => return unknown("block_predicate_type", k),
        })
    }

    pub(super) fn sparks(&self, c: &Compound) -> R<Option<Arc<Sparks>>> {
        let what = map(need(c, "particle")?)?;
        // 带参数的粒子（颜色、方块）不做
        if what.len() != 1 {
            return Ok(None);
        }
        let particle = Identifier::parse(&id(need(what, "type")?)?).map_err(|e| e.to_string())?;
        let place = |k: &str| -> R<(bool, f32, f32)> {
            let c = map(need(c, k)?)?;
            let inside = match string(need(c, "type")?)?.as_str() {
                "in_bounding_box" => true,
                "entity_position" => false,
                k => return Err(format!("Unknown element name:{k}")),
            };
            Ok((inside, opt(c, "offset", float)?.unwrap_or(0.0), opt(c, "scale", float)?.unwrap_or(1.0)))
        };
        let zero = Float { min: 0.0, max: 0.0 };
        let velocity = |k: &str| -> R<Option<(f32, Float)>> {
            let c = map(need(c, k)?)?;
            let base = c.get("base").map_or(Ok(Some(zero)), |t| Float::read(self, t))?;
            let scale = opt(c, "movement_scale", float)?.unwrap_or(0.0);
            Ok(base.map(|b| (scale, b)))
        };
        let speed = c.get("speed").map_or(Ok(Some(zero)), |t| Float::read(self, t))?;
        let (Some(h), Some(v), Some(speed)) = (velocity("horizontal_velocity")?, velocity("vertical_velocity")?, speed) else { return Ok(None) };
        Ok(Some(Arc::new(Sparks { particle, place: [place("horizontal_position")?, place("vertical_position")?], velocity: [h, v], speed })))
    }

    pub(super) fn noise(&self, c: &Compound) -> R<Option<Arc<Noise>>> {
        let one = |t: &Tag| match t {
            Tag::Compound(c) => id(need(c, "sound_id")?),
            t => id(t),
        };
        let sounds = match need(c, "sound")? {
            Tag::List(l) => l.iter().map(one).collect::<R<Vec<_>>>()?,
            t => vec![one(t)?],
        };
        if sounds.is_empty() {
            return Err("List is too short: 0, expected range [1-255]".into());
        }
        let (Some(volume), Some(pitch)) = (Float::read(self, need(c, "volume")?)?, Float::read(self, need(c, "pitch")?)?) else { return Ok(None) };
        Ok(Some(Arc::new(Noise { sounds, volume, pitch })))
    }
}

fn offset(t: &Tag) -> R<IVec3> {
    match list(t)? {
        [x, y, z] => Ok(IVec3::new(super::read::int(x)?, super::read::int(y)?, super::read::int(z)?)),
        l => Err(format!("Input is not a list of 3 ints: {}", l.len())),
    }
}
