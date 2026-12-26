//! 生物，和各类实体共用的编号、移动。照 `ServerEntity`、`ChunkMap.TrackedEntity`；每刻都发，不隔刻（openspec 变更 entity-sync D1～D4）。

use game::Game;
use protocol::game::entity::*;
use glam::{DVec3, IVec3};
use net::Bytes;
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, Uuid};
use sim::mob::shown::{Datum, Items, Start, blank, coast, item};
use sim::mob::{Kind, Mob, PLAYER, Tie};
use std::collections::HashMap;

/// 每多少刻发一次绝对位置：移动的包走不可靠通道，丢了靠它补上。
const RESYNC: u32 = 400;
/// 一刻挪了这么远以上就当是传送。
const FAR: f64 = 8.0;

/// 不在 [`item`] 里的两项。
pub const START: u8 = 100;
pub const MOD_DATA: u8 = 101;

/// 值怎么编（原版的 `EntityDataSerializers`，编号是自己的）。
mod serializer {
    pub const INT: u32 = 0;
    pub const FLOAT: u32 = 1;
    pub const CELL: u32 = 2;
    pub const START: u32 = 3;
    pub const BYTES: u32 = 4;
}

/// 编号是哪一类的。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u32)]
pub enum Class {
    Mob = 0,
    Drop = 1,
    /// 飞着的东西和奶桶，一起编号。
    Shot = 2,
    Player = 3,
}

/// 线上的编号：各类自己的编号会撞，乘 4 加上类别。玩家的从 [`PLAYER`] 往下数。
pub fn wire(class: Class, id: u32) -> i32 {
    let n = if class == Class::Player { PLAYER - id } else { id };
    ((n.wrapping_mul(4) | class as u32) & 0x7fff_ffff) as i32
}

/// [`wire`] 的反面。
pub fn unwire(id: i32) -> (Class, u32) {
    let n = id as u32 >> 2;
    match id & 3 {
        0 => (Class::Mob, n),
        1 => (Class::Drop, n),
        2 => (Class::Shot, n),
        _ => (Class::Player, PLAYER - n),
    }
}

/// 没拴着，或者拴在柱子上（那是一项状态）。
const NO_LINK: i32 = 0;

fn link(m: &Mob) -> i32 {
    match m.leash {
        Some(Tie::Hand(p)) => wire(Class::Player, p),
        Some(Tie::Mob(id)) => wire(Class::Mob, id),
        _ => NO_LINK,
    }
}

fn put(id: usize, d: &Datum) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    let serializer = match d {
        Datum::Int(n) => {
            o.write_var_int(*n);
            serializer::INT
        }
        Datum::Float(f) => {
            o.write_float(*f);
            serializer::FLOAT
        }
        Datum::Cell(c) => {
            o.write_bool(c.is_some());
            if let Some(c) = c {
                c.to_array().into_iter().for_each(|x| o.write_var_int(x));
            }
            serializer::CELL
        }
    };
    DataValue { id: id as u8, serializer, value: o.into_vec().into() }
}

fn put_start(s: Start) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    s.into_iter().for_each(|x| o.write_float(x));
    DataValue { id: START, serializer: serializer::START, value: o.into_vec().into() }
}

/// 一项状态读出来是什么。
pub enum Value {
    Item(usize, Datum),
    Start(Start),
    ModData(Bytes),
}

pub fn read(v: &DataValue) -> Result<Value, CodecError> {
    let mut i = ByteReader::new(&v.value);
    let d = match v.serializer {
        serializer::INT => Datum::Int(i.read_var_int()?),
        serializer::FLOAT => Datum::Float(i.read_float()?),
        serializer::CELL => Datum::Cell(if i.read_bool()? { Some(IVec3::new(i.read_var_int()?, i.read_var_int()?, i.read_var_int()?)) } else { None }),
        serializer::START if v.id == START => {
            let mut s = Start::default();
            for x in &mut s {
                *x = i.read_float()?;
            }
            return Ok(Value::Start(s));
        }
        serializer::BYTES if v.id == MOD_DATA => return Ok(Value::ModData(v.value.clone())),
        n => return Err(CodecError(format!("实体状态第 {} 项的编法 {n} 不认识", v.id))),
    };
    if v.id as usize >= item::COUNT {
        return Err(CodecError(format!("没有第 {} 项实体状态", v.id)));
    }
    Ok(Value::Item(v.id as usize, d))
}

/// 他那边一个实体现在在哪。
pub(super) struct Track {
    pos: DVec3,
    /// 身体、头、俯仰。
    turn: [f32; 3],
    on_ground: bool,
    /// 几刻没发绝对位置了。
    pub(super) since: u32,
}

impl Track {
    /// 刚用 `add_entity` 发过去的。
    pub(super) fn new(pos: DVec3, turn: [f32; 3], on_ground: bool) -> Track {
        Track { pos, turn, on_ground, since: 0 }
    }

    /// 挪了、转了就发。
    pub(super) fn follow(&mut self, id: i32, pos: DVec3, turn: [f32; 3], on_ground: bool, to: &ConnectionHandle) {
        let delta = pos - self.pos;
        let (moved, ground) = (delta != DVec3::ZERO, self.on_ground != on_ground);
        // 他那边加完以后是多少：差值有舍入
        let there = self.pos + delta;
        let turned = (self.turn[0], self.turn[2]) != (turn[0], turn[2]);
        let [y_rot, y_head_rot, x_rot] = turn;
        if self.since >= RESYNC || moved && (delta.length_squared() > FAR * FAR || there.distance_squared(pos) > 1e-12) {
            let _ = to.send(ClientboundEntityPositionSync { id, position: PositionPath::Linear(pos.to_array()), y_rot, x_rot, on_ground });
            (self.pos, self.since) = (pos, 0);
        } else {
            let delta = delta.to_array();
            let _ = match (moved || ground, turned) {
                (true, true) => to.send(ClientboundMoveEntityPosRot { entity_id: id, delta, y_rot, x_rot, on_ground }),
                (true, false) => to.send(ClientboundMoveEntityPos { entity_id: id, delta, on_ground }),
                (false, true) => to.send(ClientboundMoveEntityRot { entity_id: id, y_rot, x_rot, on_ground }),
                (false, false) => Ok(()),
            };
            self.pos = there;
        }
        if self.turn[1] != y_head_rot {
            let _ = to.send(ClientboundRotateHead { entity_id: id, y_head_rot });
        }
        (self.turn, self.on_ground) = (turn, on_ground);
    }
}

/// 告诉他这些没了。
pub(super) fn remove(mut gone: Vec<i32>, to: &ConnectionHandle) {
    gone.sort_unstable();
    for part in gone.chunks(MAX_ENTITY_IDS) {
        let _ = to.send(ClientboundRemoveEntities { entity_ids: part.to_vec() });
    }
}

/// 他那边这一只现在是什么样。
struct Entry {
    own: u32,
    kind: Kind,
    at: Track,
    items: Items,
    link: i32,
    data: Vec<u8>,
    /// 上次发的动作起点；只有冻住的才比。
    start: Start,
    /// 最近一次比的时候还在。
    stamp: u32,
}

#[derive(Default)]
pub struct Seen {
    mobs: HashMap<i32, Entry>,
    stamp: u32,
    /// 上次发的时候生物走过几刻。
    ticks: u64,
    /// 装模组字段用，省得每只都分配。
    buf: Vec<u8>,
}

impl Seen {
    pub fn tick(&mut self) {
        for e in self.mobs.values_mut() {
            coast(e.kind, &mut e.items);
            e.at.since += 1;
        }
    }

    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool) {
        self.stamp = self.stamp.wrapping_add(1);
        // 整群换掉了（测试视图摆场景）：编号从头数，和原来的不是同一只
        if game.mobs.tick_count() < self.ticks {
            self.ticks = game.mobs.tick_count();
            remove(self.mobs.drain().map(|(id, _)| id).collect(), to);
        }
        // 两刻之间补发时说不出这一刻走没走：照上次的
        let frozen = ticked.then(|| std::mem::replace(&mut self.ticks, game.mobs.tick_count()) == game.mobs.tick_count() || game.mobs.freeze);
        for m in &game.mobs.list {
            self.mob(m, frozen, to);
        }
        let stamp = self.stamp;
        remove(self.mobs.extract_if(|_, e| e.stamp != stamp).map(|(id, _)| id).collect(), to);
    }

    fn mob(&mut self, m: &Mob, frozen: Option<bool>, to: &ConnectionHandle) {
        let id = wire(Class::Mob, m.id);
        let mut items = m.shown(frozen.unwrap_or(false));
        let turn = [m.yaw, m.head, m.pitch];
        self.buf.clear();
        m.mod_data(&mut self.buf);
        let stamp = self.stamp;
        let mut changed = Vec::new();
        let e = match self.mobs.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => {
                let e = e.into_mut();
                if e.own != m.id {
                    // 编号绕回来撞上了还在的一只
                    if e.stamp != stamp {
                        eprintln!("生物的编号 {} 和 {} 在线上撞了，后一只不发", e.own, m.id);
                    }
                    return;
                }
                e
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                let _ = to.send(ClientboundAddEntity {
                    id,
                    uuid: Uuid(id as u128),
                    ty: m.kind.index() as u32,
                    pos: m.pos.to_array(),
                    movement: [0.0; 3],
                    x_rot: m.pitch,
                    y_rot: m.yaw,
                    y_head_rot: m.head,
                    data: m.on_ground as i32,
                });
                let start = m.start();
                if start != Start::default() {
                    changed.push(put_start(start));
                }
                v.insert(Entry { own: m.id, kind: m.kind, at: Track::new(m.pos, turn, m.on_ground), items: blank(), link: NO_LINK, data: Vec::new(), start, stamp })
            }
        };
        e.stamp = stamp;
        if frozen.is_none() {
            items[item::STILL] = e.items[item::STILL];
        }
        // 冻住的他不自己算动作，变了（测试视图摆姿势）就告诉他
        if items[item::STILL] != Datum::Int(0) && e.start != m.start() {
            e.start = m.start();
            changed.push(put_start(e.start));
        }

        e.at.follow(id, m.pos, turn, m.on_ground, to);

        changed.extend(items.iter().zip(&e.items).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, _))| put(k, a)));
        e.items = items;
        if e.data != self.buf {
            e.data.clone_from(&self.buf);
            changed.push(DataValue { id: MOD_DATA, serializer: serializer::BYTES, value: self.buf.clone().into() });
        }
        if !changed.is_empty() {
            let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
        }
        let l = link(m);
        if e.link != l {
            e.link = l;
            let _ = to.send(ClientboundSetEntityLink { source_id: id, dest_id: l });
        }
    }
}
