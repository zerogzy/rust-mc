//! 展示框、盔甲架、落沙、点燃的 TNT、扔出去的瓶子、闪电、倒下的树、活塞推着的方块。照 `ServerEntity`，和生物走同样的包
//! （openspec 变更 world-objects-sync）。编号见 `sim::object`。

use super::entity::{Class, Track, remove, wire};
use super::flight::{self, Fly, Told};
use super::interest::{self, Interest};
use crate::stack;
use glam::{DVec3, IVec3};
use protocol::game::entity::*;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, StreamCodec, Uuid};
use sim::cloud::Cloud;
use sim::item::Slot;
use sim::level::{Falling, Level, Moving, Tnt};
use sim::object::Ident;
use sim::things::{Frame, Stand};
use sim::thrown::Thrown;
use sim::timber::Timber;
use sim::weather::Bolt;
use std::collections::HashMap;
use std::sync::Arc;
use world::BlockId;
use world::blocks::reg;

/// 状态的几项：全部；倒下的树倒了多少（格子太多，只在出现时发一次）；速度和引线，有这一项的客户端自己走（`flight::put`）。
pub const ALL: u8 = 0;
pub const ANGLE: u8 = 1;
pub const MOTION: u8 = 2;
/// 盔甲架的装备同一条消息发不下时，后续三项分别补各格。
pub const GEAR: u8 = 3;
/// 一棵树最多多少格，读的时候防着乱写的数。
const MAX_CELLS: usize = 1 << 17;
/// 扔出去的东西每刻最多加速多少。原版最大的是 0.07（附魔之瓶）。
const MAX_GRAVITY: f64 = 10.0;

/// 其中一个。次序就是 `add_entity` 的 `ty`。
#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    Frame(Frame),
    Stand(Stand),
    Falling(Falling),
    Tnt(Tnt),
    Thrown(Thrown),
    Bolt(Bolt),
    Timber(Timber),
    Moving(IVec3, Moving),
    Cloud(Cloud),
}

/// 世界里现在有的，连同编号。先调 [`Level::name_objects`]。
pub fn list(lv: &Level) -> impl Iterator<Item = (u32, Thing)> {
    let k = &lv.objects;
    let frames = lv.frames.iter().map(|f| (lv.frame_key(f), Thing::Frame(f.clone())));
    let stands = lv.stands.iter().map(|s| (s.key, Thing::Stand(s.clone())));
    let falling = lv.falling.iter().map(|f| (f.key, Thing::Falling(f.clone())));
    let tnt = lv.tnt.iter().map(|t| (t.key, Thing::Tnt(t.clone())));
    let thrown = lv.thrown.iter().map(|t| (t.key, Thing::Thrown(t.clone())));
    let bolts = lv.bolts.iter().map(|b| (k.get(Ident::Bolt(b.seed)), Thing::Bolt(b.clone())));
    let timber = lv.timber.iter().map(|t| (k.get(Ident::Timber(t.id)), Thing::Timber(t.clone())));
    let moving = lv.moving.iter().map(|(&p, m)| (k.get(Ident::Moving(p)), Thing::Moving(p, *m)));
    let clouds = lv.clouds.iter().map(|c| (c.key, Thing::Cloud(Cloud { victims: Vec::new(), item: c.item.clone(), ..*c })));
    frames.chain(stands).chain(clouds).chain(falling).chain(tnt).chain(thrown).chain(bolts).chain(timber).chain(moving)
}

impl Thing {
    fn ty(&self) -> u32 {
        match self {
            Thing::Frame(_) => 0,
            Thing::Stand(_) => 1,
            Thing::Falling(_) => 2,
            Thing::Tnt(_) => 3,
            Thing::Thrown(_) => 4,
            Thing::Bolt(_) => 5,
            Thing::Timber(_) => 6,
            Thing::Moving(..) => 7,
            Thing::Cloud(_) => 8,
        }
    }

    /// 跟踪范围，单位是区块，照 `EntityType`。
    fn range(&self) -> i32 {
        match self {
            Thing::Frame(_) | Thing::Stand(_) | Thing::Falling(_) | Thing::Tnt(_) | Thing::Cloud(_) => 10,
            Thing::Thrown(_) => interest::SHOT,
            Thing::Bolt(_) => 16,
            // 原版没有，照上面的
            Thing::Timber(_) => 10,
            // 原版是方块实体，跟着区块走
            Thing::Moving(..) => interest::PLAYER,
        }
    }

    /// 是不是客户端自己走的。
    fn flies(&self) -> bool {
        matches!(self, Thing::Falling(_) | Thing::Tnt(_) | Thing::Thrown(_))
    }

    pub fn pos(&self) -> DVec3 {
        match self {
            Thing::Frame(f) => f.pos.as_dvec3(),
            Thing::Stand(s) => s.pos,
            Thing::Falling(f) => f.pos,
            Thing::Tnt(t) => t.pos,
            Thing::Thrown(t) => t.pos,
            Thing::Bolt(b) => b.pos,
            Thing::Timber(t) => t.pos,
            Thing::Moving(p, _) => p.as_dvec3(),
            Thing::Cloud(c) => c.pos,
        }
    }

    /// 除了位置，看得见的都一样。
    pub fn same(&self, o: &Thing) -> bool {
        match (self, o) {
            (Thing::Frame(a), Thing::Frame(b)) => a == b,
            (Thing::Stand(a), Thing::Stand(b)) => a.yaw == b.yaw && a.gear == b.gear,
            (Thing::Falling(a), Thing::Falling(b)) => a.id == b.id,
            (Thing::Tnt(a), Thing::Tnt(b)) => (a.fuse, a.barrel) == (b.fuse, b.barrel),
            (Thing::Thrown(a), Thing::Thrown(b)) => (a.item.clone(), a.life) == (b.item.clone(), b.life),
            (Thing::Bolt(a), Thing::Bolt(b)) => a.seed == b.seed,
            (Thing::Timber(a), Thing::Timber(b)) => a.angle == b.angle && a.id == b.id,
            (Thing::Moving(p, a), Thing::Moving(q, b)) => (p, a) == (q, b),
            // 自己缩的那点他自己算，被用掉才再发
            (Thing::Cloud(a), Thing::Cloud(b)) => a.uses == b.uses,
            _ => false,
        }
    }

    fn write(&self, deferred: &mut Option<usize>) -> Vec<u8> {
        let mut o = FriendlyByteBuf::new();
        let slot = |o: &mut FriendlyByteBuf, s: &Slot| {
            let i = s.as_ref().map_or(ItemStack::EMPTY, stack::write);
            o.write_bytes(&stack::encode(&i));
        };
        match self {
            Thing::Frame(f) => {
                f.pos.to_array().into_iter().for_each(|x| o.write_var_int(x));
                o.write_byte(f.dir as u8);
                o.write_bool(f.glow);
                o.write_byte(f.rot);
                slot(&mut o, &f.item);
            }
            Thing::Stand(s) => {
                o.write_float(s.yaw);
                for (k, s) in s.gear.iter().enumerate() {
                    if deferred.is_some() {
                        o.write_byte(0);
                        continue;
                    }
                    let item = s.as_ref().map_or(ItemStack::EMPTY, stack::write);
                    if o.len() + stack::bound(&item) <= stack::MAX_ITEM + 16 {
                        o.write_bytes(&stack::encode(&item));
                    } else {
                        o.write_byte(0);
                        *deferred = Some(k);
                    }
                }
            }
            Thing::Falling(f) => o.write_var_int(f.id as i32),
            Thing::Tnt(t) => {
                o.write_var_int(t.fuse);
                o.write_bool(t.barrel);
            }
            Thing::Thrown(t) => {
                o.write_var_int(t.life as i32);
                o.write_double(t.gravity);
                slot(&mut o, &Some(t.item.clone()));
            }
            Thing::Bolt(b) => o.write_var_long(b.seed as i64),
            Thing::Timber(t) => {
                t.dir.to_array().into_iter().chain([t.angle]).chain(t.hinge.to_array()).for_each(|x| o.write_double(x));
                t.origin.to_array().into_iter().for_each(|x| o.write_var_int(x));
                o.write_var_int(t.branches as i32);
                o.write_var_int(t.cells.len() as i32);
                for (c, id) in t.cells.iter() {
                    c.to_array().into_iter().for_each(|x| o.write_var_int(x));
                    o.write_var_int(*id as i32);
                }
            }
            Thing::Cloud(c) => {
                [c.age, c.wait_time, c.duration].into_iter().for_each(|n| o.write_int(n));
                [c.radius, c.radius_per_tick].into_iter().for_each(|x| o.write_float(x));
                slot(&mut o, &Some(c.item.clone()));
            }
            Thing::Moving(p, m) => {
                p.to_array().into_iter().for_each(|x| o.write_var_int(x));
                o.write_var_int(m.id as i32);
                o.write_byte(m.dir as u8);
                o.write_bool(m.extending);
                o.write_bool(m.source);
                o.write_float(m.progress);
                o.write_float(m.old);
            }
        }
        o.into_vec()
    }
}

/// [`Thing`] 写的那一段读回来。`item` 把物品堆换成自己的。
pub fn read(ty: u32, key: u32, pos: DVec3, v: &DataValue, mut item: impl FnMut(&ItemStack) -> Result<Slot, CodecError>) -> Result<Thing, CodecError> {
    let i = &mut ByteReader::new(&v.value);
    let cell = |i: &mut ByteReader| Ok::<_, CodecError>(IVec3::new(i.read_var_int()?, i.read_var_int()?, i.read_var_int()?));
    let block = |i: &mut ByteReader| {
        let n = i.read_var_int()?;
        u32::try_from(n).ok().filter(|&n| (n as usize) < reg().states.len()).map(|n| n as BlockId).ok_or_else(|| CodecError::new(format!("没有编号是 {n} 的方块")))
    };
    let dir = |i: &mut ByteReader| i.read_byte().and_then(|d| if d < 6 { Ok(d as usize) } else { Err(CodecError::new(format!("没有第 {d} 个朝向"))) });
    let (old, vel) = (pos, DVec3::ZERO);
    let thing = match ty {
        0 => Thing::Frame(Frame { pos: cell(i)?, dir: dir(i)?, glow: i.read_bool()?, rot: i.read_byte()? % 8, item: item(&ITEM_STACK.decode(i)?)? }),
        1 => {
            let yaw = i.read_float()?;
            let mut gear = [const { None }; 3];
            for s in &mut gear {
                *s = item(&ITEM_STACK.decode(i)?)?;
            }
            Thing::Stand(Stand { pos, old, vel, yaw, gear, hit: 0, on_ground: true, key })
        }
        2 => Thing::Falling(Falling { pos, old, vel, id: block(i)?, time: 0, fall: 0.0, key }),
        3 => Thing::Tnt(Tnt { pos, old, vel, fuse: i.read_var_int()?, barrel: i.read_bool()?, key }),
        4 => {
            let life = i.read_var_int()? as u32;
            let gravity = i.read_double()?;
            // 客户端拿它一刻一刻加；不是数的也过不去
            if !(gravity.abs() <= MAX_GRAVITY) {
                return Err(CodecError(format!("重力 {gravity} 不对")));
            }
            let item = item(&ITEM_STACK.decode(i)?)?.ok_or_else(|| CodecError::new("扔出去的是空的"))?;
            Thing::Thrown(Thrown { pos, old, vel, item, gravity, life, by: 0, key })
        }
        5 => Thing::Bolt(Bolt::replica(pos, i.read_var_long()? as u64)),
        6 => {
            let mut f = [0.0; 7];
            for x in &mut f {
                *x = i.read_double()?;
            }
            let [dx, dy, dz, angle, hx, hy, hz] = f;
            let (origin, branches) = (cell(i)?, i.read_var_int()? as usize);
            let n = i.read_count_max(MAX_CELLS)?;
            let cells = (0..n).map(|_| Ok((cell(i)?, block(i)?))).collect::<Result<Vec<_>, CodecError>>()?;
            if branches == 0 || branches > n {
                return Err(CodecError::new(format!("{n} 格的树有 {branches} 格枝干")));
            }
            Thing::Timber(Timber::replica(key, pos, DVec3::new(dx, dy, dz), angle, Arc::new(cells), branches, origin, DVec3::new(hx, hy, hz)))
        }
        7 => Thing::Moving(cell(i)?, Moving { id: block(i)?, dir: dir(i)?, extending: i.read_bool()?, source: i.read_bool()?, progress: i.read_float()?, old: i.read_float()?, born: 0, ticked: 0 }),
        8 => {
            let [age, wait_time, duration] = [i.read_int()?, i.read_int()?, i.read_int()?];
            let [radius, radius_per_tick] = [i.read_float()?, i.read_float()?];
            if [age, wait_time, duration].iter().any(|n| !(-sim::cloud::MAX_TICKS..=sim::cloud::MAX_TICKS).contains(n)) {
                return Err(CodecError::new("药水云的刻数太大"));
            }
            // 客户端每刻冒 π × 半径² 个粒子
            if !(0.0..=32.0).contains(&radius) || !radius_per_tick.is_finite() {
                return Err(CodecError(format!("药水云的半径 {radius}、每刻变 {radius_per_tick} 不对")));
            }
            let item = item(&ITEM_STACK.decode(i)?)?.ok_or_else(|| CodecError::new("药水云没有药水"))?;
            Thing::Cloud(Cloud { age, wait_time, duration, radius, radius_per_tick, key, ..Cloud::lingering(pos, item, 0) })
        }
        _ => return Err(CodecError::new(format!("没有第 {ty} 种物件"))),
    };
    if i.remaining() != 0 {
        return Err(CodecError::new(format!("物件后面多出 {} 个字节", i.remaining())));
    }
    Ok(thing)
}

pub fn read_angle(v: &DataValue) -> Result<f64, CodecError> {
    ByteReader::new(&v.value).read_double()
}

/// 只记已经排进发送队列的装备。积压时下一刻再拿当前装备和它比。
fn send_gear(id: i32, sent: &mut Stand, now: &Stand, to: &ConnectionHandle) {
    for (k, (old, slot)) in sent.gear.iter_mut().zip(&now.gear).enumerate() {
        if old == slot {
            continue;
        }
        if to.queued_bytes() >= super::inventory::BUSY {
            break;
        }
        let item = slot.as_ref().map_or(ItemStack::EMPTY, stack::write);
        let v = super::item::item_value(GEAR + k as u8, 0, stack::encode(&item));
        let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![v] });
        *old = slot.clone();
    }
}

struct Entry {
    at: Track,
    thing: Thing,
    /// 客户端自己走的才有。
    told: Option<Told>,
    stamp: u32,
}

#[derive(Default)]
pub struct Seen {
    of: HashMap<i32, Entry>,
    stamp: u32,
}

impl Seen {
    pub fn tick(&mut self) {
        self.of.values_mut().for_each(|e| e.at.since += 1);
    }

    pub fn send(&mut self, lv: &Level, to: &ConnectionHandle, near: &Interest) {
        self.stamp = self.stamp.wrapping_add(1);
        let stamp = self.stamp;
        for (key, thing) in list(lv).filter(|(_, t)| near.sees(t.range(), t.pos())) {
            // 两次编号之间新来的，下一次再发
            if key == 0 {
                continue;
            }
            let id = wire(Class::Object, key);
            let pos = thing.pos();
            let has_item = matches!(thing, Thing::Stand(_) | Thing::Frame(_) | Thing::Thrown(_) | Thing::Cloud(_));
            let value = |id: u8, value: Vec<u8>| {
                if has_item { super::item::item_value(id, 0, value) } else { DataValue { id, serializer: 0, value: value.into() } }
            };
            let mut deferred = None;
            // 让他自己走的：现在怎么动、对不对得上
            let flies = near.flight().filter(|_| thing.flies()).map(|f| (thing.motion(), f.thing(key, &thing)));
            let changed = match self.of.get_mut(&id) {
                None if has_item && to.queued_bytes() >= super::inventory::BUSY => continue,
                None => {
                    let _ = to.send(ClientboundAddEntity { id, uuid: Uuid(id as u128), ty: thing.ty(), pos: pos.to_array(), movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data: 0 });
                    let v = value(ALL, thing.write(&mut deferred));
                    let told = flies.map(|(m, kicks)| Told::new(&m, kicks));
                    self.of.insert(id, Entry { at: Track::new(pos, [0.0; 2], false), thing, told, stamp });
                    let mut list = vec![v];
                    list.extend(flies.map(|(m, ..)| flight::put(MOTION, &m)));
                    list
                }
                Some(e) => {
                    e.stamp = stamp;
                    if let (Some((m, kicks)), Some(told)) = (flies, &mut e.told) {
                        told.follow(&mut e.at, id, &m, kicks, MOTION, to);
                        // 引线、飞了几刻他自己数，数错了上面已经说了
                        e.thing.set_motion(m);
                    } else {
                        e.at.follow(id, pos, [0.0; 2], false, interest::EACH, to);
                    }
                    if let (Thing::Stand(sent), Thing::Stand(now)) = (&mut e.thing, &thing)
                        && sent.yaw == now.yaw
                    {
                        send_gear(id, sent, now, to);
                        continue;
                    }
                    let dirty = !e.thing.same(&thing);
                    if dirty && has_item && to.queued_bytes() >= super::inventory::BUSY {
                        continue;
                    }
                    let v = dirty.then(|| match &thing {
                        Thing::Timber(t) => {
                            let mut o = FriendlyByteBuf::new();
                            o.write_double(t.angle);
                            value(ANGLE, o.into_vec())
                        }
                        t => value(ALL, t.write(&mut deferred)),
                    });
                    e.thing = thing;
                    v.into_iter().collect()
                }
            };
            if !changed.is_empty() {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
            }
            if let Some(k) = deferred && let Some(Entry { thing: Thing::Stand(sent), .. }) = self.of.get_mut(&id) {
                let now = sent.clone();
                sent.gear[k..].fill(None);
                send_gear(id, sent, &now, to);
            }
        }
        remove(self.of.extract_if(|_, e| e.stamp != stamp).map(|(id, _)| id).collect(), to);
    }
}
