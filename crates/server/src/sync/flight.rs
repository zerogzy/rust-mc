//! 掉落物和飞着的东西由客户端自己走（openspec 变更 net-entity-pace）：这里照客户端的算法走一份预测，每个实体只算一次，
//! 所有人共用。真的和预测不一样了才发位置和速度，一样的隔一阵补一次。

use super::entity::Track;
use super::object::Thing;
use game::Game;
use game::drops::ItemEntity;
use glam::DVec3;
use protocol::game::entity::{ClientboundSetEntityData, DataValue};
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf};
use sim::border::Bounds;
use sim::collide::Blocks;
use sim::item::Stack;
use sim::mob::Shot;
use std::collections::HashMap;

/// 还在动着的隔几刻补一次。原版的蛋、瓶子、TNT 是 10 刻，那是给客户端纠偏的；这里算错了当刻就纠正，补是以防万一，都用 20。
const EVERY: u32 = 20;

/// 接着往下算要的全部。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub pos: DVec3,
    pub vel: DVec3,
    pub on_ground: bool,
    /// 掉落物走过几刻、TNT 的引线、瓶子飞了几刻、箭扎没扎着。
    pub count: i32,
}

/// 两端都会自己走的一种实体。
pub trait Fly: Sized {
    fn motion(&self) -> Motion;
    fn set_motion(&mut self, m: Motion);
    /// 只留接着算要的。
    fn ghost(&self) -> Self;
    fn replay(&mut self, w: &impl Blocks, border: &Bounds);
}

impl Fly for ItemEntity {
    fn motion(&self) -> Motion {
        Motion { pos: self.pos, vel: self.delta, on_ground: self.on_ground, count: self.tick_count as i32 }
    }
    fn set_motion(&mut self, m: Motion) {
        (self.pos, self.delta, self.on_ground, self.tick_count) = (m.pos, m.vel, m.on_ground, m.count as u32);
    }
    fn ghost(&self) -> Self {
        let mut g = ItemEntity::replica(self.id, self.pos, Stack::new(world::AIR, 0), 0);
        g.set_motion(self.motion());
        g
    }
    fn replay(&mut self, w: &impl Blocks, border: &Bounds) {
        ItemEntity::replay(self, w, border);
    }
}

impl Fly for Shot {
    fn motion(&self) -> Motion {
        Motion { pos: self.pos, vel: self.vel, on_ground: false, count: self.arrow.is_some_and(|a| a.in_ground) as i32 }
    }
    fn set_motion(&mut self, m: Motion) {
        (self.pos, self.vel) = (m.pos, m.vel);
        self.stick(m.count != 0);
    }
    fn ghost(&self) -> Self {
        *self
    }
    fn replay(&mut self, w: &impl Blocks, border: &Bounds) {
        self.fly(w, border);
    }
}

/// 只有 [`Thing::flies`] 的几种会走，别的不动。
impl Fly for Thing {
    fn motion(&self) -> Motion {
        let (vel, count) = match self {
            Thing::Falling(f) => (f.vel, 0),
            Thing::Tnt(t) => (t.vel, t.fuse),
            Thing::Thrown(t) => (t.vel, t.life as i32),
            Thing::Orb(o) => (o.delta, 0),
            _ => (DVec3::ZERO, 0),
        };
        Motion { pos: self.pos(), vel, on_ground: false, count }
    }
    fn set_motion(&mut self, m: Motion) {
        match self {
            Thing::Falling(f) => (f.pos, f.vel) = (m.pos, m.vel),
            Thing::Tnt(t) => (t.pos, t.vel, t.fuse) = (m.pos, m.vel, m.count),
            Thing::Thrown(t) => (t.pos, t.vel, t.life) = (m.pos, m.vel, m.count as u32),
            Thing::Orb(o) => (o.pos, o.delta) = (m.pos, m.vel),
            _ => {}
        }
    }
    fn ghost(&self) -> Self {
        self.clone()
    }
    fn replay(&mut self, w: &impl Blocks, border: &Bounds) {
        match self {
            Thing::Falling(f) => f.replay(w, border),
            Thing::Tnt(t) => t.replay(w, border),
            Thing::Thrown(t) => t.replay(w, border),
            _ => {}
        }
    }
}

struct Ghost<T> {
    of: T,
    /// 和真的对不上过几次。
    kicks: u32,
    stamp: u32,
}

/// 一类实体的预测，按编号。
struct Ghosts<T>(HashMap<u32, Ghost<T>>);

impl<T> Default for Ghosts<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<T: Fly> Ghosts<T> {
    /// 预测的往前走一刻，和真的对。`flip` = 世界刚停住或刚放开：客户端可能晚一刻知道，不管对不对得上都重发。
    fn step(&mut self, id: u32, real: &T, stamp: u32, flip: bool, walk: impl FnOnce(&mut T)) {
        let g = match self.0.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(Ghost { of: real.ghost(), kicks: 0, stamp });
                return;
            }
        };
        g.stamp = stamp;
        walk(&mut g.of);
        let now = real.motion();
        if flip || g.of.motion() != now {
            g.of.set_motion(now);
            g.kicks = g.kicks.wrapping_add(1);
        }
    }

    /// 对不上过几次；没有预测，或者预测之后又被挪了的是 None。
    fn kicks(&self, id: u32, now: &Motion) -> Option<u32> {
        self.0.get(&id).filter(|g| g.of.motion() == *now).map(|g| g.kicks)
    }
}

#[derive(Default)]
pub struct Flight {
    drops: Ghosts<ItemEntity>,
    shots: Ghosts<Shot>,
    things: Ghosts<Thing>,
    stamp: u32,
    /// 上一刻世界停着。
    still: bool,
}

impl Flight {
    /// 走完一刻、发出去之前调，一次发送只调一次。`ran` = 这一刻世界动了没有。
    pub fn foresee(&mut self, game: &Game, ran: bool, w: &impl Blocks) {
        self.stamp = self.stamp.wrapping_add(1);
        let (stamp, border) = (self.stamp, game.lv.border.bounds());
        let flip = std::mem::replace(&mut self.still, !ran) == ran;
        // 正被捡起来的已经告诉客户端了，动画是他自己的事
        for d in game.drops.list.iter().filter(|d| d.picked.is_none()) {
            self.drops.step(d.id, d, stamp, flip, |g| if ran { Fly::replay(g, w, &border) });
        }
        for s in &game.mobs.shots {
            self.shots.step(s.id, s, stamp, flip, |g| if ran { Fly::replay(g, w, &border) });
        }
        let lv = &game.lv;
        let falling = lv.falling.iter().map(|f| (f.key, Thing::Falling(f.clone())));
        let tnt = lv.tnt.iter().map(|t| (t.key, Thing::Tnt(t.clone())));
        let thrown = lv.thrown.iter().map(|t| (t.key, Thing::Thrown(t.clone())));
        for (key, t) in falling.chain(tnt).chain(thrown).filter(|(key, _)| *key != 0) {
            self.things.step(key, &t, stamp, flip, |g| if ran { Fly::replay(g, w, &border) });
        }
        self.drops.0.retain(|_, g| g.stamp == stamp);
        self.shots.0.retain(|_, g| g.stamp == stamp);
        self.things.0.retain(|_, g| g.stamp == stamp);
    }

    pub(super) fn drop(&self, d: &ItemEntity) -> Option<u32> {
        self.drops.kicks(d.id, &d.motion())
    }

    pub(super) fn shot(&self, s: &Shot) -> Option<u32> {
        self.shots.kicks(s.id, &s.motion())
    }

    pub(super) fn thing(&self, key: u32, t: &Thing) -> Option<u32> {
        self.things.kicks(key, &t.motion())
    }
}

/// 告诉过一个人的速度，和那时对不上过几次。
pub(super) struct Told {
    vel: DVec3,
    kicks: Option<u32>,
}

impl Told {
    /// 球的方向受玩家位置影响，按固定间隔校正，不用投射物的影子预测。
    pub(super) fn orb(&mut self, at: &mut Track, id: i32, m: &Motion, kicks: u32, to: &ConnectionHandle) {
        if at.since < 20 && self.kicks == Some(kicks) {
            return;
        }
        self.kicks = Some(kicks);
        let moved = at.has_moved(m.pos, false);
        if moved {
            at.put(id, m.pos, [0.0; 2], false, to);
        }
        at.since = 0;
        if moved || self.vel.distance_squared(m.vel) > 1e-7 || m.vel == DVec3::ZERO && self.vel != m.vel {
            self.vel = m.vel;
            let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![put(super::object::MOTION, m)] });
        }
    }

    /// 刚用 `add_entity` 发过去的，速度跟着在状态里（[`put`]）。
    pub(super) fn new(m: &Motion, kicks: Option<u32>) -> Self {
        Self { vel: m.vel, kicks }
    }

    /// 该发就发位置和速度。`kicks` 见 [`Ghosts::kicks`]，`slot` = 速度是这类实体的第几项状态。
    pub(super) fn follow(&mut self, at: &mut Track, id: i32, m: &Motion, kicks: Option<u32>, slot: u8, to: &ConnectionHandle) {
        let wrong = match kicks {
            Some(_) => kicks != self.kicks,
            None => !at.is_at(m.pos, m.on_ground) || self.vel != m.vel,
        };
        self.kicks = kicks;
        // 停在地上的掉落物速度还在变（每 4 刻才落一次），补的时候只看位置
        if wrong || at.is_stale() || at.since >= EVERY && at.has_moved(m.pos, m.on_ground) {
            at.put(id, m.pos, [0.0; 2], m.on_ground, to);
            self.vel = m.vel;
            let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![put(slot, m)] });
        }
    }
}

/// 速度和走过几刻。速度发原数：客户端要算得和这边一位不差。是 0 的方向只占一位。
pub(super) fn put(slot: u8, m: &Motion) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    let v = m.vel.to_array();
    o.write_byte((0..3).filter(|&i| v[i].to_bits() != 0).map(|i| 1 << i).sum());
    v.into_iter().filter(|x| x.to_bits() != 0).for_each(|x| o.write_double(x));
    o.write_var_int(m.count);
    DataValue { id: slot, serializer: 0, value: o.into_vec().into() }
}

/// 一个方向上一刻最多几格。再快的客户端走一步要看太多格子，会卡住。
const FASTEST: f64 = 1000.0;

/// 经验球每刻沿扫过的整个长方体收集碰撞盒。光限制每轴速度挡不住斜向的巨大体积。
pub fn read_orb(v: &DataValue) -> Result<(DVec3, i32), CodecError> {
    let (vel, count) = read(v)?;
    // 碰撞箱宽半格，取整、相邻格和这一刻加速度都算在余量内。
    if (vel.abs().ceil() + 5.0).element_product() > 32768.0 {
        return Err(CodecError(format!("经验球单刻碰撞范围过大：{vel}")));
    }
    Ok((vel, count))
}

/// [`put`] 写的：速度、走过几刻。
pub fn read(v: &DataValue) -> Result<(DVec3, i32), CodecError> {
    let mut i = ByteReader::new(&v.value);
    let has = i.read_byte()?;
    let mut vel = [0.0; 3];
    for (k, x) in vel.iter_mut().enumerate() {
        if has & 1 << k != 0 {
            *x = i.read_double()?;
        }
    }
    let vel = DVec3::from_array(vel);
    // 不是数的也过不去
    if !vel.to_array().iter().all(|v| v.abs() <= FASTEST) {
        return Err(CodecError(format!("速度 {vel} 太快")));
    }
    // 往后还要一刻一刻加减，留出余地
    match i.read_var_int()? {
        n @ 0..=0x3FFF_FFFF => Ok((vel, n)),
        n => Err(CodecError(format!("走过 {n} 刻"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(vel: DVec3, count: i32) -> DataValue {
        put(3, &Motion { pos: DVec3::ZERO, vel, on_ground: false, count })
    }

    #[test]
    fn 读回来一样() {
        for vel in [DVec3::ZERO, DVec3::new(0.1, -0.0, 1e-300), DVec3::new(-FASTEST, 0.0, FASTEST)] {
            let (got, n) = read(&motion(vel, 80)).unwrap();
            assert_eq!((got.to_array().map(f64::to_bits), n), (vel.to_array().map(f64::to_bits), 80));
        }
    }

    #[test]
    fn 经验球限制碰撞体积() {
        assert!(read_orb(&motion(DVec3::splat(FASTEST), 0)).is_err());
        assert!(read_orb(&motion(DVec3::splat(-FASTEST), 0)).is_err());
        assert!(read_orb(&motion(DVec3::splat(10.0), 0)).is_ok());
        assert!(read_orb(&motion(DVec3::X * FASTEST, 0)).is_ok());
    }

    #[test]
    fn 坏的读不出来() {
        for x in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e9, -1000.5] {
            assert!(read(&motion(DVec3::new(0.0, x, 0.0), 0)).is_err(), "速度 {x}");
        }
        for n in [-1, i32::MIN, i32::MAX] {
            assert!(read(&motion(DVec3::ZERO, n)).is_err(), "{n} 刻");
        }
        let mut short = motion(DVec3::ONE, 0);
        short.value = short.value.slice(..10);
        assert!(read(&short).is_err(), "短了一截");
    }
}
