//! 命令做出来的画面：展示实体、后处理效果（openspec 变更 net-display）。照 `ServerEntity`、`ClientboundPostEffectsPacket`。客户端的那一半在 `client/src/replica/display.rs`。

use super::entity::{Class, Track, remove, wire};
use super::interest::{self, Interest};
use game::Game;
use glam::DVec3;
use protocol::game::entity::*;
use protocol::game::misc::ClientboundPostEffects;
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, Uuid};
use sim::commands::entities::{Thing, ThingKind};
use sim::commands::nbt::Tag;
use std::collections::HashMap;
use world::Identifier;

/// 跟踪范围，单位是区块（`EntityType.BLOCK_DISPLAY`、`INTERACTION` 等的 `clientTrackingRange`）。
const RANGE: i32 = 10;

struct Entry {
    at: Track,
    /// 上次发的，位置不算。
    thing: Thing,
    stamp: u32,
}

#[derive(Default)]
pub struct Seen {
    things: HashMap<i32, Entry>,
    stamp: u32,
    effects: Vec<String>,
}

/// 除了位置，看得见的都一样。
fn same(a: &Thing, b: &Thing) -> bool {
    (a.yaw, a.pitch, rides(a)) == (b.yaw, b.pitch, rides(b)) && a.data == b.data
}

/// 骑着东西的跟着滑过去，别的挪动是当场的（[`Thing::slide`]）。
fn rides(t: &Thing) -> bool {
    t.slide != DVec3::ZERO
}

fn write(t: &Thing) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    o.write_float(t.yaw);
    o.write_float(t.pitch);
    o.write_bool(rides(t));
    o.write_bytes(&Tag::Compound(t.data.clone()).to_bytes());
    DataValue { id: 0, serializer: 0, value: o.into_vec().into() }
}

/// [`write`] 写的读回来，连同骑没骑着东西。`ty` 是 `add_entity` 里的。
pub fn read(ty: u32, id: u32, pos: DVec3, v: &DataValue) -> Result<(Thing, bool), CodecError> {
    if v.id != 0 || v.serializer != 0 {
        return Err(CodecError::new("展示实体的字段或序列化编号不对"));
    }
    let kind = *ThingKind::ALL.get(ty as usize).ok_or_else(|| CodecError::new(format!("没有第 {ty} 种展示实体")))?;
    let i = &mut ByteReader::new(&v.value);
    let (yaw, pitch, rides) = (i.read_float()?, i.read_float()?, i.read_bool()?);
    // 前面两个小数、一个真假
    let data = match Tag::from_bytes(&v.value[9..]).map_err(CodecError::new)? {
        Tag::Compound(c) => c,
        t => return Err(CodecError::new(format!("展示实体的数据不能是 {}", t.type_name()))),
    };
    Ok((Thing::replica(id, kind, pos, (yaw, pitch), &data), rides))
}

impl Seen {
    pub fn tick(&mut self) {
        self.things.values_mut().for_each(|e| e.at.since += 1);
    }

    /// 他身上的后处理效果，收的人是 `game.id`。发不出去的已经断了，下一刻会收到他离开的事件。
    pub fn send_effects(&mut self, game: &Game, to: &ConnectionHandle) {
        let engine = &game.cmd.engine;
        if self.effects != engine.post_effects() {
            self.effects = engine.post_effects().to_vec();
            let _ = to.send(ClientboundPostEffects { post_effects: self.effects.iter().filter_map(|e| Identifier::try_parse(e)).collect() });
        }
    }

    pub fn send(&mut self, now: &[Thing], to: &ConnectionHandle, near: &Interest) {
        self.stamp = self.stamp.wrapping_add(1);
        // `Marker` 的 `clientTrackingRange` 是 0
        for t in now.iter().filter(|t| t.kind != ThingKind::Marker && near.sees(RANGE, t.pos)) {
            let id = wire(Class::Display, t.id);
            let changed = match self.things.get_mut(&id) {
                None => {
                    let ty = ThingKind::ALL.iter().position(|k| *k == t.kind).unwrap_or(0) as u32;
                    let _ = to.send(ClientboundAddEntity { id, uuid: Uuid(id as u128), ty, pos: t.pos.to_array(), movement: [0.0; 3], x_rot: 0.0, y_rot: 0.0, y_head_rot: 0.0, data: 0 });
                    self.things.insert(id, Entry { at: Track::new(t.pos, [0.0; 2], false), thing: t.clone(), stamp: self.stamp });
                    true
                }
                Some(e) => {
                    e.stamp = self.stamp;
                    e.at.follow(id, t.pos, [0.0; 2], false, interest::EACH, to);
                    let changed = !same(&e.thing, t);
                    if changed {
                        e.thing = t.clone();
                    }
                    changed
                }
            };
            if changed {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: vec![write(t)] });
            }
        }
        remove(self.things.extract_if(|_, e| e.stamp != self.stamp).map(|(id, _)| id).collect(), to);
    }
}
