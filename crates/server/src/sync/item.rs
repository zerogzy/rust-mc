//! 掉落物、飞着的东西（蛋、土块）。照 `ServerEntity`、`ItemEntity`（openspec 变更 entity-sync D5）。

use super::Scene;
use super::entity::{Class, Track, remove, wire};
use super::flight::{self, Fly, Told};
use super::interest::{self, Interest};
use crate::stack;
use game::drops::ItemEntity;
use protocol::game::entity::*;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, StreamCodec, Uuid};
use sim::item::Stack;
use sim::mob::{PLAYER, Shot};
use std::collections::HashMap;

/// 掉落物的几项状态：是什么；出现了多少刻（上下浮动、转圈用）；这一刻没走（停着、还没加载）；速度，有这一项的客户端自己走
/// （`flight::put`）。
pub const STACK: u8 = 0;
pub const AGE: u8 = 1;
pub const HALTED: u8 = 2;
pub const MOTION: u8 = 3;

/// [`Class::Shot`] 里哪一种（`add_entity` 的 `ty`）。
pub const SHOT: u32 = 0;
/// 箭：带着朝向。
pub const ARROW: u32 = 1;
/// 扔出去的几项状态：速度；箭着没着火；箭上药水的颜色。
pub const SHOT_MOTION: u8 = 0;
pub const SHOT_FIRE: u8 = 1;
pub const SHOT_COLOR: u8 = 2;

pub(super) fn put_stack(s: &Stack) -> DataValue {
    item_value(STACK, 0, stack::encode(&stack::write(s)))
}

pub(super) fn item_value(id: u8, serializer: u32, value: Vec<u8>) -> DataValue {
    let serializer = if value.len() > protocol::game::types::MAX_DATA { DataValue::LARGE_ITEM } else { serializer };
    DataValue { id, serializer, value: value.into() }
}

/// 读出来的交给 `stack::read` 换成自己的物品堆。
pub fn read_stack(v: &DataValue) -> Result<ItemStack, CodecError> {
    let mut i = ByteReader::new(&v.value);
    let s = ITEM_STACK.decode(&mut i)?;
    if i.remaining() == 0 { Ok(s) } else { Err(CodecError::new(format!("物品后面多出 {} 个字节", i.remaining()))) }
}

fn put_int(id: u8, n: u32) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(n as i32);
    DataValue { id, serializer: 1, value: o.into_vec().into() }
}

pub fn read_int(v: &DataValue) -> Result<u32, CodecError> {
    if v.serializer != 1 {
        return Err(CodecError::new("整数的序列化编号不对"));
    }
    let mut i = ByteReader::new(&v.value);
    let n = i.read_var_int()?;
    if i.remaining() != 0 {
        return Err(CodecError::new("整数后面有多余数据"));
    }
    Ok(n as u32)
}

struct Entry {
    at: Track,
    told: Told,
    stack: Stack,
    /// 他那边数到几了。
    age: u32,
    halted: bool,
    /// 上次比的时候真的是几。
    real_age: u32,
    /// 已经告诉他被捡走了：动画和去掉都是他自己的事。
    taken: bool,
    stamp: u32,
}

#[derive(Default)]
pub struct Seen {
    drops: HashMap<i32, Entry>,
    /// 位置、速度、着没着火、药水的颜色、最后见到它是哪一次。
    shots: HashMap<i32, (Track, Told, bool, i32, u32)>,
    stamp: u32,
}

impl Seen {
    pub fn tick(&mut self) {
        for e in self.drops.values_mut() {
            e.age += !e.halted as u32;
            e.at.since += 1;
        }
        self.shots.values_mut().for_each(|(at, ..)| at.since += 1);
    }

    pub fn send(&mut self, scene: &Scene, to: &ConnectionHandle, ticked: bool, near: &Interest) {
        self.stamp = self.stamp.wrapping_add(1);
        let stamp = self.stamp;
        for d in scene.drops.iter().filter(|d| near.sees(interest::DROP, d.pos)) {
            self.item(d, to, ticked, near);
        }
        for s in scene.shots.iter().filter(|s| near.sees(interest::SHOT, s.pos)) {
            self.shot(s, to, near);
        }
        let mut gone: Vec<i32> = self.drops.extract_if(|_, e| e.stamp != stamp).filter(|(_, e)| !e.taken).map(|(id, _)| id).collect();
        gone.extend(self.shots.extract_if(|_, e| e.4 != stamp).map(|(id, _)| id));
        remove(gone, to);
    }

    fn item(&mut self, d: &ItemEntity, to: &ConnectionHandle, ticked: bool, near: &Interest) {
        let id = wire(Class::Drop, d.id);
        // 还没发的下次再建。已在视野里的保留上次发过的内容，避免误发移除。
        if !d.stack.contents().is_empty() {
            match self.drops.get_mut(&id) {
                Some(e) if e.stack != d.stack && to.queued_bytes() >= super::inventory::BUSY => {
                    e.stamp = self.stamp;
                    return;
                }
                None if to.queued_bytes() >= super::inventory::BUSY => return,
                _ => {}
            }
        }
        let mut changed = Vec::new();
        let (m, flies) = (d.motion(), near.flight().map(|f| f.drop(d)));
        let e = self.drops.entry(id).or_insert_with(|| {
            let _ = to.send(add(id, 0, d.pos.to_array(), d.on_ground as i32));
            changed.extend([put_stack(&d.stack), put_int(AGE, d.age)]);
            changed.extend(flies.map(|_| flight::put(MOTION, &m)));
            Entry { at: Track::new(d.pos, [0.0; 2], d.on_ground), told: Told::new(&m, flies.flatten()), stack: d.stack.clone(), age: d.age, halted: false, real_age: d.age.wrapping_sub(1), taken: false, stamp: 0 }
        });
        e.stamp = self.stamp;
        if e.taken {
            return;
        }
        match flies {
            Some(kicks) => e.told.follow(&mut e.at, id, &m, kicks, MOTION, to),
            None => _ = e.at.follow(id, d.pos, [0.0; 2], d.on_ground, interest::EACH, to),
        }
        if d.picked.is_some() {
            e.taken = true;
            if !changed.is_empty() {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
            }
            let _ = to.send(ClientboundTakeItemEntity { item_id: id, player_id: wire(Class::Player, PLAYER), amount: d.stack.count as i32 });
            return;
        }
        if e.stack != d.stack {
            e.stack = d.stack.clone();
            changed.push(put_stack(&d.stack));
        }
        if ticked {
            let halted = e.real_age == d.age;
            if e.halted != halted {
                e.halted = halted;
                changed.push(put_int(HALTED, halted as u32));
            }
            e.real_age = d.age;
        }
        if e.age != d.age {
            e.age = d.age;
            changed.push(put_int(AGE, d.age));
        }
        if !changed.is_empty() {
            let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
        }
    }

    fn shot(&mut self, s: &Shot, to: &ConnectionHandle, near: &Interest) {
        let id = wire(Class::Shot, s.id);
        let (m, flies) = (s.motion(), near.flight().map(|f| f.shot(s)));
        // 每刻都发位置的（单人的房主）不自己飞：箭的朝向、扎着没有跟着位置一起给
        let (turn, stuck) = s.arrow.as_ref().map_or(([0.0; 2], false), |a| ([a.y_rot, a.x_rot], a.in_ground));
        let (at, told, burning, color, stamp) = self.shots.entry(id).or_insert_with(|| {
            let mut p = add(id, SHOT, s.pos.to_array(), s.item as i32);
            if let Some(a) = &s.arrow {
                (p.ty, p.y_rot, p.x_rot) = (ARROW, a.y_rot, a.x_rot);
            }
            let _ = to.send(p);
            if flies.is_some() {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![flight::put(SHOT_MOTION, &m)] });
            }
            (Track::new(s.pos, turn, false), Told::new(&m, flies.flatten()), false, -1, 0)
        });
        let fire = s.arrow.clone().is_some_and(|a| a.fire > 0);
        if *burning != fire {
            *burning = fire;
            let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![put_int(SHOT_FIRE, fire as u32)] });
        }
        let now = s.arrow.as_ref().map_or(-1, |a| a.color);
        if *color != now {
            *color = now;
            let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![put_int(SHOT_COLOR, now as u32)] });
        }
        match flies {
            Some(kicks) => told.follow(at, id, &m, kicks, SHOT_MOTION, to),
            None => _ = at.follow(id, s.pos, turn, stuck, interest::EACH, to),
        }
        *stamp = self.stamp;
    }
}

fn add(id: i32, ty: u32, pos: [f64; 3], data: i32) -> ClientboundAddEntity {
    ClientboundAddEntity { id, uuid: Uuid(id as u128), ty, pos, movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data }
}
