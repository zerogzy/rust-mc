//! 声音、粒子和别的一次性表现怎么写成包、怎么读回来、发给多远以内的（openspec 变更 net-effects D2～D4）。
//! 照 26.3 `ServerLevel.playSeededSound`、`levelEvent`、`sendParticles`、`explode`、`runBlockEvents`，`PlayerList.broadcast`。

use crate::stack;
use game::drops::Rng;
use game::guns::data::named;
use game::guns::shoot::Flying;
use game::show::{DESTROY_BLOCK, POTION_SPLASH, Particle, Show, Source};
use glam::{DVec3, IVec3};
use net::Bytes;
use protocol::game::block::ClientboundBlockEvent;
use protocol::game::level::{ClientboundExplode, ClientboundLevelEvent, ClientboundLevelParticles, ClientboundSound, RandomizationType};
use protocol::game::misc::ClientboundStopSound;
use protocol::game::show::ClientboundShow;
use protocol::game::types::{SoundHolder, SoundSource};
use protocol::{AnyPacket, ByteReader, CodecError, FriendlyByteBuf, Received};
use sim::item::Stack;
use sim::particle::ParticleCmd;
use sim::player::parkour::Fx;
use std::sync::{Arc, LazyLock};
use world::blocks::reg;
use world::{AIR, BlockId, Identifier};

/// 世界事件、爆炸、方块事件传多远（`ServerLevel.levelEvent`、`explode`、`runBlockEvents`）。
const NEAR: f64 = 64.0;
/// 粒子传多远。平常的 32 格由客户端筛（`particles::FAR`），见 design.md D2。
const PARTICLES: f64 = 512.0;
/// 普通爆炸的音量；别的音量只出声，不出烟。
const LOUD: f32 = 4.0;
/// 我们自己的粒子的命名空间。
const OURS: &str = "rust_mc";
/// 一批里最多多少样（树砸下来的碎屑、飞着的东西）。
const MAX_LIST: usize = 1 << 16;

/// 一个要发的包：给多远以内的，None = 都给。
pub struct Out {
    pub packet: AnyPacket,
    pub near: Option<(DVec3, f64)>,
}

impl Out {
    /// 在 `pos` 的人收不收得到（`PlayerList.broadcast`）。
    pub fn reaches(&self, pos: DVec3) -> bool {
        self.near.is_none_or(|(at, range)| at.distance_squared(pos) < range * range)
    }

    pub(crate) fn near<T: std::any::Any + Send + Sync>(packet: T, at: DVec3, range: f64) -> Out {
        Out { packet: Arc::new(packet), near: Some((at, range)) }
    }

    fn all<T: std::any::Any + Send + Sync>(packet: T) -> Out {
        Out { packet: Arc::new(packet), near: None }
    }
}

/// 收到的一件。
#[derive(Clone, Debug)]
pub enum Effect {
    Show(Show),
    /// 飞着的榴弹、火箭、手雷现在的样子，换掉原来的。
    Missiles(Vec<Flying>),
}

fn source(s: Source) -> Option<SoundSource> {
    match s {
        Source::Weather => Some(SoundSource::Weather),
        Source::Blocks => Some(SoundSource::Blocks),
        Source::Neutral => Some(SoundSource::Neutral),
        Source::Players => Some(SoundSource::Players),
        // `Level::SOUND_SOURCES` 的次序就是 `SoundSource` 的
        Source::Of(n) => SoundSource::ALL.get(n as usize).copied(),
    }
}

fn bell() -> BlockId {
    static BELL: LazyLock<BlockId> = LazyLock::new(|| reg().default_of("minecraft:bell").unwrap_or(AIR));
    *BELL
}

/// 声音的名字：没写命名空间的是原版的。写不成名字的放不出来，也就不发。
fn sound_id(name: &str) -> Option<Identifier> {
    let id = Identifier::parse(name).ok();
    if id.is_none() {
        world::log::warn_once(format!("声音 “{name}” 不是合法的名字，不发"));
    }
    id
}

fn direct(location: Identifier) -> SoundHolder {
    SoundHolder::Direct { location, fixed_range: None }
}

/// `SoundEvent.getRange`。
pub fn range(volume: f32) -> f64 {
    if volume > 1.0 { 16.0 * volume as f64 } else { 16.0 }
}

/// 一件表现写成包。`at` = 那一格是什么方块。不用发的（名字不合法）是 None。
pub fn write(show: Show, rng: &mut Rng, at: &dyn Fn(IVec3) -> BlockId) -> Option<Out> {
    Some(match show {
        Show::Sound { sound, source: from, pos, volume, pitch, spread } => {
            let pitch = if spread == 0.0 { pitch } else { pitch + (rng.f() - rng.f()) * spread };
            let seed = (rng.d() * i64::MAX as f64) as i64;
            let packet = ClientboundSound { sound: direct(sound_id(&sound)?), source: source(from)?, pos: pos.to_array(), volume, pitch, seed };
            // `playsound` 给谁听已经由命令算好了
            if matches!(from, Source::Of(_)) { Out::all(packet) } else { Out::near(packet, pos, range(volume)) }
        }
        Show::StopSound { source: from, sound } => {
            let name = match &sound {
                Some(s) => Some(sound_id(s)?),
                None => None,
            };
            Out::all(ClientboundStopSound { source: from.and_then(|n| source(Source::Of(n))), name })
        }
        Show::LevelEvent { event, pos, data } => {
            // 距离从方块的角上量，同原版
            let corner = pos.floor();
            Out::near(ClientboundLevelEvent { ty: event as i32, pos: corner.as_ivec3().to_array(), data: data as i32, global_event: false }, corner, NEAR)
        }
        Show::LevelParticles { particle, pos, dist, count } => {
            let (path, thing) = match particle {
                Particle::Named(n) => (n, None),
                Particle::Item(id) => ("item", Some(id)),
            };
            let id = Identifier::of(OURS, path).ok()?;
            particles(ParticleCmd { thing, ..plain(id, pos, count, dist) })
        }
        Show::Particles(c) => particles(c),
        Show::Explode { center, radius, volume } if volume == LOUD => Out::near(
            ClientboundExplode {
                center: center.to_array(),
                radius,
                block_count: 0,
                // 击退在权威一侧已经加到玩家身上了
                player_knockback: None,
                explosion_particle: Identifier::parse("minecraft:explosion_emitter").ok()?,
                explosion_particle_options: Bytes::new(),
                explosion_sound: direct(sound_id("entity.generic.explode")?),
                block_particles: Vec::new(),
                play_sound: true,
            },
            center,
            NEAR,
        ),
        Show::Explode { center, volume, .. } => {
            let pitch = (1.0 + (rng.f() - rng.f()) * 0.2) * 0.7;
            return write(Show::Sound { sound: "entity.generic.explode".into(), source: Source::Blocks, pos: center, volume, pitch, spread: 0.0 }, rng, at);
        }
        Show::Lid { pos, open } => block_event(pos, open as u8, at(pos)),
        Show::Ring { pos, dir } => block_event(pos, dir as u8, bell()),
        own => return Some(write_own(own)),
    })
}

fn plain(particle: Identifier, pos: DVec3, count: u32, dist: DVec3) -> ParticleCmd {
    ParticleCmd { particle, color: None, scale: 1.0, thing: None, pos, count, dist, speed: 0.0 }
}

fn block_event(pos: IVec3, b1: u8, block: BlockId) -> Out {
    Out::near(ClientboundBlockEvent { pos: pos.to_array(), b0: 1, b1, block }, pos.as_dvec3(), NEAR)
}

fn particles(c: ParticleCmd) -> Out {
    let (d, v) = (c.dist.as_vec3(), c.speed as f32);
    let mut o = FriendlyByteBuf::new();
    let flags = c.color.is_some() as u8 | ((c.scale != 1.0) as u8) << 1 | (c.thing.is_some() as u8) << 2;
    if flags != 0 {
        o.write_byte(flags);
        if let Some(color) = c.color {
            o.write_int(color as i32);
        }
        if c.scale != 1.0 {
            o.write_float(c.scale);
        }
        if let Some(id) = c.thing {
            o.write_var_int(id as i32);
        }
    }
    let packet = ClientboundLevelParticles {
        particle: c.particle,
        options: o.into_vec().into(),
        override_limiter: false,
        always_show: false,
        pos: c.pos.to_array(),
        x_dist: d.x,
        y_dist: d.y,
        z_dist: d.z,
        x_max_speed: v,
        y_max_speed: v,
        z_max_speed: v,
        count: c.count.min(i32::MAX as u32) as i32,
        randomization_type: RandomizationType::Default,
    };
    Out::near(packet, c.pos, PARTICLES)
}

/// 飞着的东西现在的样子。
pub fn missiles(list: &[Flying]) -> Out {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(list.len() as i32);
    list.iter().for_each(|m| put_flying(&mut o, m));
    own(MISSILES, o, None)
}

// ---------- 自己的几种 ----------

const SURVEY: u32 = 0;
const CRASH: u32 = 1;
const TRAIL: u32 = 2;
const FIREWORK: u32 = 3;
const FLIP: u32 = 4;
const TAP: u32 = 5;
const FLUSHED: u32 = 6;
const BOUNCE: u32 = 7;
const PARKOUR: u32 = 8;
const GUN_HIT: u32 = 9;
const BURST: u32 = 10;
const SMOKE: u32 = 11;
const RUMBLE: u32 = 12;
const LAUNCH: u32 = 13;
const MISSILES: u32 = 14;

/// 枪的特效里客户端画得出来的（`client::guns::effects`），别的名字它本来就不画。
const GUN_EFFECTS: [&str; 9] = ["laser", "tracer", "tracer_025", "tracerminigun", "explosion", "explosion_big", "debris", "blood", "blood_mist"];
/// 烟，同上。
static TRAILS: LazyLock<Vec<String>> = LazyLock::new(|| ["chem_trail", "grenade_trail", "javelin_trail"].map(String::from).to_vec());

fn own(kind: u32, data: FriendlyByteBuf, near: Option<(DVec3, f64)>) -> Out {
    Out { packet: Arc::new(ClientboundShow { kind, data: data.into_vec().into() }), near }
}

fn write_own(show: Show) -> Out {
    let mut o = FriendlyByteBuf::new();
    let (kind, at) = match show {
        Show::Survey { pos } => {
            put_block_pos(&mut o, pos);
            (SURVEY, Some(pos.as_dvec3()))
        }
        Show::Crash { wood, leaves } => {
            for list in [&wood, &leaves] {
                o.write_var_int(list.len().min(MAX_LIST) as i32);
                for (pos, id) in list.iter().take(MAX_LIST) {
                    put_vec(&mut o, *pos);
                    o.write_var_int(*id as i32);
                }
            }
            (CRASH, wood.first().or(leaves.first()).map(|b| b.0))
        }
        Show::Trail { pos, vel } => {
            put_vec(&mut o, pos);
            put_vec(&mut o, vel);
            (TRAIL, Some(pos))
        }
        Show::Firework { pos, vel, tag } => {
            put_vec(&mut o, pos);
            put_vec(&mut o, vel);
            // 同一枚火箭的样子，借火箭这件物品写
            put_stack(&mut o, &Stack { tag, ..rocket() });
            (FIREWORK, Some(pos))
        }
        Show::Flip { pos, i } => {
            put_block_pos(&mut o, pos);
            o.write_byte(i);
            (FLIP, Some(pos.as_dvec3()))
        }
        Show::Tap { pos } => {
            put_block_pos(&mut o, pos);
            (TAP, Some(pos.as_dvec3()))
        }
        Show::Flushed { pos, stack } => {
            put_vec(&mut o, pos);
            put_stack(&mut o, &stack);
            (FLUSHED, Some(pos))
        }
        Show::Bounce { pos, high } => {
            put_vec(&mut o, pos);
            o.write_bool(high);
            (BOUNCE, Some(pos))
        }
        Show::Parkour(f) => {
            let at = match f {
                Fx::Dust { pos, v, id, at } => {
                    o.write_byte(0);
                    put_vec(&mut o, pos);
                    put_vec(&mut o, v);
                    o.write_var_int(id as i32);
                    put_block_pos(&mut o, at);
                    pos
                }
                Fx::EndRod { pos, v } => {
                    o.write_byte(1);
                    put_vec(&mut o, pos);
                    put_vec(&mut o, v);
                    pos
                }
                Fx::Destroy(at, id) => {
                    o.write_byte(2);
                    put_block_pos(&mut o, at);
                    o.write_var_int(id as i32);
                    at.as_dvec3()
                }
            };
            (PARKOUR, Some(at))
        }
        Show::GunHit { off, muzzle, at, effects } => {
            o.write_bool(off);
            put_vec(&mut o, muzzle);
            put_vec(&mut o, at);
            put_names(&mut o, effects);
            (GUN_HIT, None)
        }
        Show::Burst { name, pos, size } => {
            put_names(&mut o, [name]);
            put_vec(&mut o, pos);
            o.write_float(size);
            (BURST, None)
        }
        Show::Smoke { trails, from, to } => {
            put_names(&mut o, trails);
            for v in [from.0, from.1, to.0, to.1] {
                put_vec(&mut o, v);
            }
            (SMOKE, None)
        }
        Show::Rumble { pos, power } => {
            put_vec(&mut o, pos);
            o.write_float(power);
            (RUMBLE, None)
        }
        Show::Launch(m) => {
            put_flying(&mut o, &m);
            (LAUNCH, None)
        }
        Show::LevelEvent { .. } | Show::Sound { .. } | Show::StopSound { .. } | Show::LevelParticles { .. } | Show::Particles(_) | Show::Explode { .. } | Show::Lid { .. } | Show::Ring { .. } => {
            unreachable!("有原版的包")
        }
    };
    own(kind, o, at.map(|at| (at, NEAR)))
}

fn put_vec(o: &mut FriendlyByteBuf, v: DVec3) {
    v.to_array().map(|n| o.write_double(n));
}

fn put_block_pos(o: &mut FriendlyByteBuf, p: IVec3) {
    p.to_array().map(|n| o.write_int(n));
}

fn put_names<S: AsRef<str>>(o: &mut FriendlyByteBuf, names: impl IntoIterator<Item = S, IntoIter: ExactSizeIterator>) {
    let names = names.into_iter();
    o.write_var_int(names.len() as i32);
    for n in names {
        // 数据里的名字都很短，超了 32767 字节才会写不进去
        let _ = o.write_utf(n.as_ref());
    }
}

fn rocket() -> Stack {
    Stack::named("firework_rocket", 1).expect("有烟花火箭")
}

/// 只给看个样子，不带里面的东西。
fn put_stack(o: &mut FriendlyByteBuf, s: &Stack) {
    o.write_bytes(&stack::encode(&stack::plain(s)));
}

fn put_flying(o: &mut FriendlyByteBuf, m: &Flying) {
    o.write_var_int(m.id as i32);
    put_names(o, [m.item]);
    for v in [m.pos[0], m.pos[1], m.vel] {
        put_vec(o, v);
    }
    o.write_bool(m.burning);
}

// ---------- 读回来 ----------

fn bad(what: impl std::fmt::Display) -> CodecError {
    CodecError(format!("表现的包不对：{what}"))
}

/// 方块状态的编号，不在表里的不要：后面直接拿它查表。
fn block_id(n: i32) -> Result<BlockId, CodecError> {
    let id = n as u32;
    if (id as usize) < reg().states.len() { Ok(id) } else { Err(bad(format!("没有编号是 {id} 的方块"))) }
}

/// 物品的编号。
fn item_id(n: i32) -> Result<BlockId, CodecError> {
    let id = n as u32;
    if reg().item_of(id).is_some() { Ok(id) } else { Err(bad(format!("没有编号是 {id} 的物品"))) }
}

fn finite(v: [f64; 3]) -> Result<DVec3, CodecError> {
    let v = DVec3::from_array(v);
    if v.is_finite() { Ok(v) } else { Err(bad("位置不是数")) }
}

fn get_vec(i: &mut ByteReader) -> Result<DVec3, CodecError> {
    finite([i.read_double()?, i.read_double()?, i.read_double()?])
}

fn get_block_pos(i: &mut ByteReader) -> Result<IVec3, CodecError> {
    Ok(IVec3::new(i.read_int()?, i.read_int()?, i.read_int()?))
}

fn get_names<'a>(i: &mut ByteReader<'a>) -> Result<Vec<&'a str>, CodecError> {
    let n = i.read_count_max(64)?;
    (0..n).map(|_| i.read_str(32767)).collect()
}

fn gun_effect(name: &str) -> Option<&'static str> {
    GUN_EFFECTS.into_iter().find(|&n| n == name)
}

fn get_flying(i: &mut ByteReader) -> Result<Flying, CodecError> {
    let id = i.read_var_int()? as u32;
    let names = get_names(i)?;
    let item = names.first().and_then(|n| named(n)).ok_or_else(|| bad(format!("没有 {names:?} 这种飞行物")))?;
    let (old, now, vel) = (get_vec(i)?, get_vec(i)?, get_vec(i)?);
    Ok(Flying { id, item: &item.name, pos: [old, now], vel, burning: i.read_bool()? })
}

/// 一个包是不是表现，是的话读回来。
pub fn read(p: &Received) -> Option<Result<Effect, CodecError>> {
    let show = if let Some(p) = p.get::<ClientboundSound>() {
        read_sound(p)
    } else if let Some(p) = p.get::<ClientboundStopSound>() {
        Ok(Show::StopSound { source: p.source.map(|s| s as u8), sound: p.name.map(short) })
    } else if let Some(p) = p.get::<ClientboundLevelEvent>() {
        read_level_event(p)
    } else if let Some(p) = p.get::<ClientboundLevelParticles>() {
        read_particles(p)
    } else if let Some(p) = p.get::<ClientboundExplode>() {
        finite(p.center).map(|center| Show::Explode { center, radius: p.radius, volume: LOUD })
    } else if let Some(p) = p.get::<ClientboundBlockEvent>() {
        read_block_event(p)
    } else {
        let p = p.get::<ClientboundShow>()?;
        let mut i = ByteReader::new(&p.data);
        let read = read_own(p.kind, &mut i);
        return Some(read.and_then(|e| if i.remaining() == 0 { Ok(e) } else { Err(bad(format!("第 {} 种后面多了 {} 字节", p.kind, i.remaining()))) }));
    };
    Some(show.map(Effect::Show))
}

/// 原版的声音写回不带命名空间的样子。
fn short(id: Identifier) -> String {
    id.as_str().strip_prefix("minecraft:").unwrap_or(id.as_str()).into()
}

fn read_sound(p: &ClientboundSound) -> Result<Show, CodecError> {
    let SoundHolder::Direct { location, .. } = &p.sound else { return Err(bad("没有同步过声音的注册表")) };
    Ok(Show::Sound { sound: short(*location), source: Source::Of(p.source as u8), pos: finite(p.pos)?, volume: p.volume, pitch: p.pitch, spread: 0.0 })
}

fn read_level_event(p: &ClientboundLevelEvent) -> Result<Show, CodecError> {
    let corner = IVec3::from_array(p.pos).as_dvec3();
    let event = p.ty as u32;
    let (pos, data) = match event {
        DESTROY_BLOCK => (corner + 0.5, block_id(p.data)?),
        // `LevelEventHandler.potionSplashParticles`：`Vec3.atBottomCenterOf`
        POTION_SPLASH => (corner + DVec3::new(0.5, 0.0, 0.5), item_id(p.data)?),
        _ => (corner + 0.5, p.data as u32),
    };
    Ok(Show::LevelEvent { event, pos, data })
}

fn read_particles(p: &ClientboundLevelParticles) -> Result<Show, CodecError> {
    let (pos, dist) = (finite(p.pos)?, finite([p.x_dist, p.y_dist, p.z_dist].map(f64::from))?);
    let mut c = ParticleCmd { speed: p.x_max_speed as f64, ..plain(p.particle, pos, p.count.max(0) as u32, dist) };
    let mut i = ByteReader::new(&p.options);
    if i.remaining() > 0 {
        let flags = i.read_byte()?;
        if flags & 1 != 0 {
            c.color = Some(i.read_int()? as u32);
        }
        if flags & 2 != 0 {
            c.scale = i.read_float()?;
        }
        if flags & 4 != 0 {
            let id = i.read_var_int()?;
            c.thing = Some(block_id(id).or_else(|_| item_id(id))?);
        }
    }
    if p.particle.namespace() != OURS {
        return Ok(Show::Particles(c));
    }
    let particle = c.thing.map_or(Particle::Named(p.particle.path()), Particle::Item);
    Ok(Show::LevelParticles { particle, pos, dist, count: c.count })
}

fn read_block_event(p: &ClientboundBlockEvent) -> Result<Show, CodecError> {
    let pos = IVec3::from_array(p.pos);
    if p.block != bell() {
        Ok(Show::Lid { pos, open: p.b1 > 0 })
    } else if p.b1 < 6 {
        Ok(Show::Ring { pos, dir: p.b1 as usize })
    } else {
        Err(bad(format!("没有第 {} 个方向", p.b1)))
    }
}

fn read_own(kind: u32, i: &mut ByteReader) -> Result<Effect, CodecError> {
    let crumbs = |i: &mut ByteReader| -> Result<Vec<(DVec3, BlockId)>, CodecError> {
        let n = i.read_count_max(MAX_LIST)?;
        (0..n).map(|_| Ok((get_vec(i)?, block_id(i.read_var_int()?)?))).collect()
    };
    Ok(Effect::Show(match kind {
        SURVEY => Show::Survey { pos: get_block_pos(i)? },
        CRASH => Show::Crash { wood: crumbs(i)?, leaves: crumbs(i)? },
        TRAIL => Show::Trail { pos: get_vec(i)?, vel: get_vec(i)? },
        FIREWORK => {
            let (pos, vel, s) = (get_vec(i)?, get_vec(i)?, stack::read_plain(i)?);
            if s.id != rocket().id {
                return Err(bad(format!("{} 不是烟花火箭", s.name())));
            }
            Show::Firework { pos, vel, tag: s.tag }
        }
        FLIP => Show::Flip { pos: get_block_pos(i)?, i: i.read_byte()? },
        TAP => Show::Tap { pos: get_block_pos(i)? },
        FLUSHED => Show::Flushed { pos: get_vec(i)?, stack: stack::read_plain(i)? },
        BOUNCE => Show::Bounce { pos: get_vec(i)?, high: i.read_bool()? },
        PARKOUR => Show::Parkour(match i.read_byte()? {
            0 => Fx::Dust { pos: get_vec(i)?, v: get_vec(i)?, id: block_id(i.read_var_int()?)?, at: get_block_pos(i)? },
            1 => Fx::EndRod { pos: get_vec(i)?, v: get_vec(i)? },
            2 => Fx::Destroy(get_block_pos(i)?, block_id(i.read_var_int()?)?),
            n => return Err(bad(format!("没有第 {n} 种跑酷的粒子"))),
        }),
        GUN_HIT => {
            let (off, muzzle, at) = (i.read_bool()?, get_vec(i)?, get_vec(i)?);
            Show::GunHit { off, muzzle, at, effects: get_names(i)?.into_iter().filter_map(gun_effect).collect() }
        }
        BURST => {
            let name = get_names(i)?.first().copied().and_then(gun_effect);
            let (pos, size) = (get_vec(i)?, i.read_float()?);
            Show::Burst { name: name.unwrap_or(""), pos, size }
        }
        SMOKE => {
            let names = get_names(i)?;
            // 有几个名字时画第一个画得出来的
            let trails = names.iter().find_map(|n| TRAILS.iter().find(|t| t == n)).map_or(&[][..], std::slice::from_ref);
            Show::Smoke { trails, from: (get_vec(i)?, get_vec(i)?), to: (get_vec(i)?, get_vec(i)?) }
        }
        RUMBLE => Show::Rumble { pos: get_vec(i)?, power: i.read_float()? },
        LAUNCH => Show::Launch(get_flying(i)?),
        MISSILES => {
            let n = i.read_count_max(MAX_LIST)?;
            return Ok(Effect::Missiles((0..n).map(|_| get_flying(i)).collect::<Result<_, _>>()?));
        }
        n => return Err(bad(format!("没有第 {n} 种"))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 自己的几种，写了再读。
    fn round(show: Show) -> String {
        let out = write_own(show);
        let p = out.packet.downcast_ref::<ClientboundShow>().unwrap();
        let mut i = ByteReader::new(&p.data);
        let read = read_own(p.kind, &mut i).unwrap();
        assert_eq!(i.remaining(), 0, "读完了");
        format!("{read:?}")
    }

    fn all() -> Vec<Show> {
        let (a, b, at) = (DVec3::new(1.25, -64.0, 3e7), DVec3::new(-0.5, 0.0, 9.75), IVec3::new(-5, 70, 9));
        let id = reg().default_of("minecraft:stone").unwrap();
        let item = reg().item("minecraft:diamond").unwrap();
        // 包里写的是内容，所以这几样要真的登记过
        let star = sim::item::Burst { shape: 1, colors: vec![0xFF], fade: vec![0xFF00], trail: true, twinkle: true };
        let firework = sim::item::firework_id(&sim::item::Firework { flight: 2, bursts: vec![star] });
        let (title, comps) = (sim::item::title_id("老伙计"), sim::components::load(r#"{"minecraft:max_stack_size":7}"#));
        assert!(title != 0 && comps != 0, "前提：登记得上");
        let shot = game::guns::data::data().defs.iter().find(|d| d.shot.is_some()).expect("有会飞的");
        vec![
            Show::Survey { pos: at },
            Show::Crash { wood: vec![(a, id), (b, id)], leaves: vec![(b, id)] },
            Show::Trail { pos: a, vel: b },
            Show::Firework { pos: a, vel: b, tag: firework },
            Show::Flip { pos: at, i: 3 },
            Show::Tap { pos: at },
            Show::Flushed { pos: a, stack: Stack { id: item, count: 5, damage: 6, tag: 7, title, comps } },
            Show::Bounce { pos: a, high: true },
            Show::Parkour(Fx::Dust { pos: a, v: b, id, at }),
            Show::Parkour(Fx::EndRod { pos: a, v: b }),
            Show::Parkour(Fx::Destroy(at, id)),
            Show::GunHit { off: true, muzzle: a, at: b, effects: vec!["laser", "tracer"] },
            Show::Burst { name: "blood_mist", pos: a, size: 1.5 },
            Show::Smoke { trails: &TRAILS[1..2], from: (a, b), to: (b, a) },
            Show::Rumble { pos: a, power: 3.0 },
            Show::Launch(Flying { id: 4, item: &shot.name, pos: [a, b], vel: a, burning: true }),
        ]
    }

    #[test]
    fn 自己的几种写了再读一样() {
        for s in all() {
            assert_eq!(round(s.clone()), format!("{:?}", Effect::Show(s)));
        }
    }

    #[test]
    fn 少一个字节就读不出来() {
        for s in all() {
            let out = write_own(s);
            let p = out.packet.downcast_ref::<ClientboundShow>().unwrap();
            for n in 0..p.data.len() {
                assert!(read_own(p.kind, &mut ByteReader::new(&p.data[..n])).is_err(), "第 {} 种的前 {n} 字节", p.kind);
            }
        }
    }
}
