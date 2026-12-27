//! 掉落物、飞着的东西（蛋、土块）、奶桶。照 `ServerEntity`、`ItemEntity`（openspec 变更 entity-sync D5）。

use super::entity::{Class, Track, remove, wire};
use super::interest::{self, Interest};
use crate::stack;
use game::Game;
use game::drops::ItemEntity;
use protocol::game::entity::*;
use protocol::game::types::{ITEM_STACK, ItemStack};
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, StreamCodec, Uuid};
use sim::backpack::{self, Look};
use sim::item::Stack;
use sim::level::Level;
use sim::mob::farm::Pail;
use sim::mob::{PLAYER, Shot};
use std::collections::HashMap;

/// 掉落物的几项状态：是什么；出现了多少刻（上下浮动、转圈用）；这一刻没走（停着、还没加载）。
pub const STACK: u8 = 0;
pub const AGE: u8 = 1;
pub const HALTED: u8 = 2;

/// [`Class::Shot`] 里哪一种（`add_entity` 的 `ty`）。
pub const SHOT: u32 = 0;
pub const PAIL: u32 = 1;
/// 奶桶的几项状态：几份奶；踢翻了多少刻，不是 0 的两边自己往上数。
pub const MILK: u8 = 0;
pub const SPILT: u8 = 1;

pub(super) fn put_stack(s: &Stack, lv: &Level) -> DataValue {
    DataValue { id: STACK, serializer: 0, value: stack::encode(&stack::write(s, lv)).into() }
}

/// 读出来的交给 `stack::read` 换成自己的物品堆。
pub fn read_stack(v: &DataValue) -> Result<ItemStack, CodecError> {
    let mut i = ByteReader::new(&v.value);
    let s = ITEM_STACK.decode(&mut i)?;
    if i.remaining() == 0 { Ok(s) } else { Err(CodecError::new(format!("物品后面多出 {} 个字节", i.remaining()))) }
}

/// 背包的外观会自己变，物品堆不变，要另外比。
fn look(s: &Stack, lv: &Level) -> Option<Look> {
    backpack::is_backpack(s.id).then(|| lv.pack_look(s.tag))
}

fn put_int(id: u8, n: u32) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(n as i32);
    DataValue { id, serializer: 1, value: o.into_vec().into() }
}

pub fn read_int(v: &DataValue) -> Result<u32, CodecError> {
    ByteReader::new(&v.value).read_var_int().map(|n| n as u32)
}

struct Entry {
    at: Track,
    stack: Stack,
    look: Option<Look>,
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
    shots: HashMap<i32, (Track, u32)>,
    pails: HashMap<i32, (Track, [u32; 2], u32)>,
    stamp: u32,
}

impl Seen {
    pub fn tick(&mut self) {
        for e in self.drops.values_mut() {
            e.age += !e.halted as u32;
            e.at.since += 1;
        }
        self.shots.values_mut().for_each(|(at, _)| at.since += 1);
        for (at, [_, spilt], _) in self.pails.values_mut() {
            at.since += 1;
            // 和他那边一样到顶就停
            *spilt = (*spilt + (*spilt > 0) as u32).min(u16::MAX as u32);
        }
    }

    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool, near: &Interest) {
        self.stamp = self.stamp.wrapping_add(1);
        let stamp = self.stamp;
        for d in game.drops.list.iter().filter(|d| near.sees(interest::DROP, d.pos)) {
            self.item(d, &game.lv, to, ticked);
        }
        for s in game.mobs.shots.iter().filter(|s| near.sees(interest::SHOT, s.pos)) {
            self.shot(s, to);
        }
        // 奶桶原版没有，照掉落物
        for p in game.mobs.pails.iter().filter(|p| p.id != 0 && near.sees(interest::DROP, p.pos)) {
            self.pail(p, to);
        }
        let mut gone: Vec<i32> = self.drops.extract_if(|_, e| e.stamp != stamp).filter(|(_, e)| !e.taken).map(|(id, _)| id).collect();
        gone.extend(self.shots.extract_if(|_, e| e.1 != stamp).map(|(id, _)| id));
        gone.extend(self.pails.extract_if(|_, e| e.2 != stamp).map(|(id, _)| id));
        remove(gone, to);
    }

    fn item(&mut self, d: &ItemEntity, lv: &Level, to: &ConnectionHandle, ticked: bool) {
        let id = wire(Class::Drop, d.id);
        let look = look(&d.stack, lv);
        let mut changed = Vec::new();
        let e = self.drops.entry(id).or_insert_with(|| {
            let _ = to.send(add(id, 0, d.pos.to_array(), d.on_ground as i32));
            changed.extend([put_stack(&d.stack, lv), put_int(AGE, d.age)]);
            Entry { at: Track::new(d.pos, [0.0; 2], d.on_ground), stack: d.stack, look, age: d.age, halted: false, real_age: d.age.wrapping_sub(1), taken: false, stamp: 0 }
        });
        e.stamp = self.stamp;
        if e.taken {
            return;
        }
        e.at.follow(id, d.pos, [0.0; 2], d.on_ground, interest::EACH, to);
        if d.picked.is_some() {
            e.taken = true;
            if !changed.is_empty() {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
            }
            let _ = to.send(ClientboundTakeItemEntity { item_id: id, player_id: wire(Class::Player, PLAYER), amount: d.stack.count as i32 });
            return;
        }
        if e.stack != d.stack || e.look != look {
            (e.stack, e.look) = (d.stack, look);
            changed.push(put_stack(&d.stack, lv));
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

    fn shot(&mut self, s: &Shot, to: &ConnectionHandle) {
        let id = wire(Class::Shot, s.id);
        let e = self.shots.entry(id).or_insert_with(|| {
            let _ = to.send(add(id, SHOT, s.pos.to_array(), s.item as i32));
            (Track::new(s.pos, [0.0; 2], false), 0)
        });
        e.0.follow(id, s.pos, [0.0; 2], false, interest::EACH, to);
        e.1 = self.stamp;
    }

    fn pail(&mut self, p: &Pail, to: &ConnectionHandle) {
        let id = wire(Class::Shot, p.id);
        let (at, sent, stamp) = self.pails.entry(id).or_insert_with(|| {
            let _ = to.send(add(id, PAIL, p.pos.to_array(), 0));
            (Track::new(p.pos, [0.0; 2], false), [0; 2], 0)
        });
        at.follow(id, p.pos, [0.0; 2], false, interest::EACH, to);
        let now = [p.milk as u32, p.spilt as u32];
        let changed: Vec<_> = [MILK, SPILT].into_iter().zip(now).zip(*sent).filter(|((_, a), b)| a != b).map(|((k, a), _)| put_int(k, a)).collect();
        if !changed.is_empty() {
            let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
        }
        (*sent, *stamp) = (now, self.stamp);
    }
}

fn add(id: i32, ty: u32, pos: [f64; 3], data: i32) -> ClientboundAddEntity {
    ClientboundAddEntity { id, uuid: Uuid(id as u128), ty, pos, movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data }
}
