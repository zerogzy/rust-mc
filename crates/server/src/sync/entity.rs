//! 生物，和各类实体共用的编号、移动。照 `ServerEntity`、`ChunkMap.TrackedEntity`（openspec 变更 entity-sync D1～D4）。

use super::Scene;
use super::interest::{self, Interest};
use protocol::game::entity::*;
use protocol::game::types::ItemStack;
use protocol::game::motion::{ClientboundEntityMove, Pose, is_near, pack};
use glam::{DVec3, IVec3};
use net::Bytes;
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, Uuid};
use sim::commands::EntityId;
use sim::mob::shown::{Datum, Items, Start, blank, coast, item};
use sim::mob::{Kind, Mob, PLAYER, Tie};
use std::collections::HashMap;

/// 站着不动也每多少刻发一次位置（`ServerEntity`）。
const RESYNC: u32 = 400;

/// 不在 [`item`] 里的两项。
pub const START: u8 = 100;
pub const MOD_DATA: u8 = 101;
/// 头朝哪，单人和发绝对位置时用，别的时候在移动的包里。`rotate_head` 走不可靠通道又只在变了时发，丢了就一直歪着，所以放进状态里。
pub const HEAD: u8 = 102;

/// 值怎么编（原版的 `EntityDataSerializers`，编号是自己的）。
mod serializer {
    pub const INT: u32 = 0;
    pub const FLOAT: u32 = 1;
    pub const CELL: u32 = 2;
    pub const START: u32 = 3;
    pub const BYTES: u32 = 4;
    pub const STACK: u32 = 5;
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
    /// 展示框、落沙这些，编号见 `sim::object`。
    Object = 4,
    /// 柱子上的绳结，编号是拴在上面的随便哪只生物的。只用在客户端点它的包里。
    Knot = 5,
    /// 命令实体：展示实体、`interaction`、标记这些（`sim::commands::Thing`）。
    Display = 6,
}

/// 线上的编号：各类自己的编号会撞，乘 8 加上类别。玩家的从 [`PLAYER`] 往下数。
pub fn wire(class: Class, id: u32) -> i32 {
    let n = if class == Class::Player { PLAYER - id } else { id };
    ((n.wrapping_mul(8) | class as u32) & 0x7fff_ffff) as i32
}

/// [`wire`] 的反面。没有的类别当成物件，编号到时候对不上。
pub fn unwire(id: i32) -> (Class, u32) {
    let n = id as u32 >> 3;
    match id & 7 {
        0 => (Class::Mob, n),
        1 => (Class::Drop, n),
        2 => (Class::Shot, n),
        3 => (Class::Player, PLAYER.wrapping_sub(n)),
        5 => (Class::Knot, n),
        6 => (Class::Display, n),
        _ => (Class::Object, n),
    }
}

/// 命令认得的实体在线上的编号。
pub fn whose(id: EntityId) -> i32 {
    match id {
        EntityId::Player(n) => wire(Class::Player, n),
        EntityId::Mob(n) => wire(Class::Mob, n),
        EntityId::Item(n) => wire(Class::Drop, n),
        EntityId::Thing(n) => wire(Class::Display, n),
    }
}

/// [`whose`] 的反面；命令不认的是 None。
pub fn who(id: i32) -> Option<EntityId> {
    match unwire(id) {
        (Class::Player, n) => Some(EntityId::Player(n)),
        (Class::Mob, n) => Some(EntityId::Mob(n)),
        (Class::Drop, n) => Some(EntityId::Item(n)),
        (Class::Display, n) => Some(EntityId::Thing(n)),
        (Class::Shot | Class::Object | Class::Knot, _) => None,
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
        Datum::Item(s) => {
            let value = crate::stack::encode(&s.as_ref().map_or(ItemStack::EMPTY, crate::stack::plain));
            return DataValue { id: id as u8, serializer: serializer::STACK, value: value.into() };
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
    Head(f32),
}

pub fn read(v: &DataValue) -> Result<Value, CodecError> {
    let mut i = ByteReader::new(&v.value);
    let d = match v.serializer {
        serializer::INT => Datum::Int(i.read_var_int()?),
        serializer::FLOAT if v.id == HEAD => return Ok(Value::Head(i.read_float()?)),
        serializer::FLOAT => Datum::Float(i.read_float()?),
        serializer::CELL => Datum::Cell(if i.read_bool()? { Some(IVec3::new(i.read_var_int()?, i.read_var_int()?, i.read_var_int()?)) } else { None }),
        serializer::STACK => Datum::Item(crate::stack::slot(&mut i, true)?),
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
    /// 身体、俯仰。
    turn: [f32; 2],
    on_ground: bool,
    /// 几刻没发绝对位置了。
    pub(super) since: u32,
    /// 动了还没发的，一刻一步。
    path: Vec<PositionStep>,
    /// 离上次看该不该发过了几刻，只有 [`Self::glide`] 用。
    waited: u32,
    /// 头：告诉过他的、现在的。头不单独转的（玩家、东西）一直是 0。
    head: [f32; 2],
}

impl Track {
    /// 刚用 `add_entity` 发过去的。
    pub(super) fn new(pos: DVec3, turn: [f32; 2], on_ground: bool) -> Track {
        Track { pos, turn, on_ground, since: 0, path: Vec::new(), waited: 0, head: [0.0; 2] }
    }

    /// 头也另转的，刚发过去时朝 `head`。
    fn with_head(self, head: f32) -> Track {
        Track { head: [head; 2], ..self }
    }

    fn is_head_turned(&self) -> bool {
        pack(self.head[0]) != pack(self.head[1])
    }

    /// 挪了、转了就发，`every` 刻发一次，中间几刻的位置一起带上；`hurry` = 有别的状态要发，不等了（`ServerEntity.sendChanges`）。
    /// 返回这一刻轮没轮到发。
    /// 走可靠通道：`move_entity_*` 是差值、走不可靠通道，真线路上丢一个就一直偏着（openspec 变更 entity-drift）。
    /// 网络上发 [`ClientboundEntityMove`]，和上次的差，按次序到（openspec 变更 net-compact D2），照原版取整，头也在里面
    /// （openspec 变更 net-vanilla-precision）；单人的不编码，发绝对的，一位不差。
    pub(super) fn follow(&mut self, id: i32, pos: DVec3, turn: [f32; 2], on_ground: bool, (every, hurry): (u32, bool), to: &ConnectionHandle) -> bool {
        let stale = self.is_stale();
        if self.path.is_empty() && !stale && self.is_still(pos, turn, to) && self.on_ground == on_ground {
            return hurry || self.since.is_multiple_of(every);
        }
        self.path.push(PositionStep { position: pos.to_array(), tick_offset: self.path.len() as i32 + 1 });
        if (self.path.len() as u32) < every && !hurry && !stale {
            return false;
        }
        self.ship(id, pos, turn, on_ground, false, to);
        true
    }

    /// 和告诉过他的比，没挪也没转。
    fn is_still(&self, pos: DVec3, turn: [f32; 2], to: &ConnectionHandle) -> bool {
        if to.is_memory_connection() {
            return (self.pos, self.turn) == (pos, turn);
        }
        let from = Pose { pos: self.pos.to_array(), turn: self.turn };
        is_near(&from, &Pose { pos: pos.to_array(), turn }) && !self.is_head_turned()
    }

    /// 自己报位置的（玩家），照 `SteppedInterpolationTracker`：每 `every` 刻看一次，只发那一刻在哪，中间几刻匀开。
    /// 他报来的位置和服务端的刻对不齐，有的刻一份没有、下一刻两份，照实放别人看着就是一顿一跳。
    pub(super) fn glide(&mut self, id: i32, pos: DVec3, turn: [f32; 2], on_ground: bool, (every, hurry): (u32, bool), to: &ConnectionHandle) {
        self.waited += 1;
        if self.waited < every && !hurry && !self.is_stale() {
            return;
        }
        let (from, n) = (self.pos, std::mem::take(&mut self.waited));
        if !self.is_still(pos, turn, to) {
            self.path.extend((1..n).map(|i| PositionStep { position: from.lerp(pos, i as f64 / n as f64).to_array(), tick_offset: i as i32 }));
        }
        self.follow(id, pos, turn, on_ground, (every, true), to);
    }

    /// 上次告诉他的就是这里。
    pub(super) fn is_at(&self, pos: DVec3, on_ground: bool) -> bool {
        (self.pos, self.on_ground) == (pos, on_ground)
    }

    /// 动得值得说，照 `ServerEntity.TOLERANCE_LEVEL_POSITION`：停下来以前每刻只挪一点点的不算。
    pub(super) fn has_moved(&self, pos: DVec3, on_ground: bool) -> bool {
        self.pos.distance_squared(pos) >= 7.6293945E-6 || self.on_ground != on_ground
    }

    /// 太久没说了。
    pub(super) fn is_stale(&self) -> bool {
        self.since >= RESYNC
    }

    /// 不管变没变都发，只发现在的，一位不差：客户端从这里自己往前算。
    pub(super) fn put(&mut self, id: i32, pos: DVec3, turn: [f32; 2], on_ground: bool, to: &ConnectionHandle) {
        self.path.clear();
        self.path.push(PositionStep { position: pos.to_array(), tick_offset: 1 });
        self.ship(id, pos, turn, on_ground, true, to);
    }

    /// 攒着的路发出去，最后一步就是 `pos`。`exact` = 不取整，头不带在里面。
    fn ship(&mut self, id: i32, pos: DVec3, turn: [f32; 2], on_ground: bool, exact: bool, to: &ConnectionHandle) {
        let from = Pose { pos: self.pos.to_array(), turn: self.turn };
        let path = std::mem::take(&mut self.path);
        let head = (!exact && self.is_head_turned()).then(|| pack(self.head[1]));
        let short = if self.is_stale() || to.is_memory_connection() {
            None
        } else if exact {
            ClientboundEntityMove::between(id, from, &path, turn, on_ground)
        } else {
            ClientboundEntityMove::near(id, from, &path, turn, head, on_ground)
        };
        let mut told = self.head[0];
        let _ = if let Some(short) = short {
            if head.is_some() {
                told = self.head[1];
            }
            to.send(short)
        } else {
            let position = if path.len() == 1 { PositionPath::Linear(pos.to_array()) } else { PositionPath::Stepped(path) };
            let [y_rot, x_rot] = turn;
            to.send(ClientboundEntityPositionSync { id, position, y_rot, x_rot, on_ground })
        };
        *self = Track { head: [told, self.head[1]], ..Track::new(pos, turn, on_ground) };
    }

    /// 轮到发了，移动的包里又没带上头的：返回头朝哪，写进状态（[`HEAD`]）。
    fn untold_head(&mut self, to: &ConnectionHandle) -> Option<f32> {
        let [told, now] = self.head;
        let turned = if to.is_memory_connection() { told != now } else { self.is_head_turned() };
        turned.then(|| {
            self.head[0] = now;
            now
        })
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
    /// 背上坐着的玩家，线上的编号。
    riders: Vec<i32>,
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
}

impl Seen {
    pub fn tick(&mut self) {
        for e in self.mobs.values_mut() {
            coast(e.kind, &mut e.items);
            e.at.since += 1;
        }
    }

    /// `mods` 见 `sync::Task::mods`。
    pub fn send(&mut self, scene: &Scene, to: &ConnectionHandle, ticked: bool, near: &Interest, mods: &[(usize, Vec<u8>)]) {
        self.stamp = self.stamp.wrapping_add(1);
        // 整群换掉了（测试视图摆场景）：编号从头数，和原来的不是同一只
        if scene.mob_ticks < self.ticks {
            self.ticks = scene.mob_ticks;
            remove(self.mobs.drain().map(|(id, _)| id).collect(), to);
        }
        // 在这一刻的位置前面：客户端打生物时要说画面上是第几刻（openspec 变更 lag-compensation）
        if ticked && !to.is_memory_connection() && self.ticks != scene.mob_ticks {
            let _ = to.send(ClientboundMobTick { tick: scene.mob_ticks as u32 });
        }
        // 两刻之间补发时说不出这一刻走没走：照上次的
        let frozen = ticked.then(|| std::mem::replace(&mut self.ticks, scene.mob_ticks) == scene.mob_ticks || scene.freeze);
        let mut mods = mods.iter().peekable();
        for (i, m) in scene.mobs.iter().enumerate().filter(|(_, m)| near.sees(interest::mob(m.kind), m.pos)) {
            let data = mods.next_if(|d| d.0 == i).map_or(&[][..], |d| &d.1);
            self.mob(m, frozen, near.every(interest::MOB_EVERY), data, &scene.riders, to);
        }
        let stamp = self.stamp;
        remove(self.mobs.extract_if(|_, e| e.stamp != stamp).map(|(id, _)| id).collect(), to);
    }

    fn mob(&mut self, m: &Mob, frozen: Option<bool>, every: u32, data: &[u8], riders: &[(u32, u32)], to: &ConnectionHandle) {
        let id = wire(Class::Mob, m.id);
        let mut items = m.shown(frozen.unwrap_or(false));
        let turn = [m.yaw, m.pitch];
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
                v.insert(Entry { own: m.id, kind: m.kind, at: Track::new(m.pos, turn, m.on_ground).with_head(m.head), items: blank(), link: NO_LINK, riders: Vec::new(), data: Vec::new(), start, stamp })
            }
        };
        e.stamp = stamp;
        if frozen.is_none() {
            items[item::STILL] = e.items[item::STILL].clone();
        }
        // 冻住的他不自己算动作，变了（测试视图摆姿势）就告诉他
        if items[item::STILL] != Datum::Int(0) && e.start != m.start() {
            e.start = m.start();
            changed.push(put_start(e.start));
        }

        changed.extend(items.iter().zip(&e.items).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, _))| put(k, a)));
        e.items = items;
        if e.data != data {
            e.data = data.to_vec();
            changed.push(DataValue { id: MOD_DATA, serializer: serializer::BYTES, value: data.to_vec().into() });
        }
        // 转头不算状态变了，跟着位置的间隔发
        e.at.head[1] = m.head;
        if e.at.follow(id, m.pos, turn, m.on_ground, (every, !changed.is_empty()), to)
            && let Some(head) = e.at.untold_head(to)
        {
            let mut o = FriendlyByteBuf::new();
            o.write_float(head);
            changed.push(DataValue { id: HEAD, serializer: serializer::FLOAT, value: o.into_vec().into() });
        }
        if !changed.is_empty() {
            let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
        }
        let riders = riders.iter().filter(|r| r.1 == m.id).map(|r| wire(Class::Player, r.0));
        if !riders.clone().eq(e.riders.iter().copied()) {
            e.riders = riders.collect();
            let _ = to.send(ClientboundSetPassengers { vehicle: id, passengers: e.riders.clone() });
        }
        let l = link(m);
        if e.link != l {
            e.link = l;
            let _ = to.send(ClientboundSetEntityLink { source_id: id, dest_id: l });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::item::Stack;
    use sim::mob::monster::EquipmentSlot;

    /// 身上的东西整件过去：旗帜的图案在组件里，只发编号就成了素的（vanilla-extra-banners）。
    #[test]
    fn worn_items_arrive_whole() {
        let comps = sim::components::load(r#"{"minecraft:max_stack_size":7}"#);
        assert!(!comps.is_empty(), "前提：登记得上");
        let hat = Stack::named("white_banner", 1).unwrap().with_comps(comps);
        let sword = Stack { damage: 9, ..Stack::named("iron_sword", 1).unwrap() };
        let mut m = Mob::replica(1, Kind::from_index(0), DVec3::ZERO, 0.0, 0.0, 0.0);
        m.set_item_slot(EquipmentSlot::Head, Some(hat.clone()));
        m.set_item_slot(EquipmentSlot::MainHand, Some(sword.clone()));

        // 照 `send` 发的：只发和上次不一样的
        let arrive = |now: &Items, last: &mut Items| {
            let sent: Vec<DataValue> = now.iter().zip(last.iter()).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, _))| put(k, a)).collect();
            for v in &sent {
                let Ok(Value::Item(k, d)) = read(v) else { panic!("第 {} 项读不回来", v.id) };
                last[k] = d;
            }
        };
        let mut there = blank();
        arrive(&m.shown(false), &mut there);
        let mut copy = Mob::replica(1, Kind::from_index(0), DVec3::ZERO, 0.0, 0.0, 0.0);
        copy.show(&there);
        assert_eq!(copy.item_by_slot(EquipmentSlot::Head), Some(hat.clone()));
        assert_eq!(copy.item_by_slot(EquipmentSlot::MainHand), Some(sword));
        assert_eq!(copy.item_by_slot(EquipmentSlot::Chest), None);

        // 只换组件也要发，脱下来就没了
        m.set_item_slot(EquipmentSlot::Head, Some(hat.with_comps(Default::default())));
        m.set_item_slot(EquipmentSlot::MainHand, None);
        arrive(&m.shown(false), &mut there);
        copy.show(&there);
        assert_eq!(copy.item_by_slot(EquipmentSlot::Head).map(|s| s.comps().clone()), Some(Default::default()));
        assert_eq!(copy.item_by_slot(EquipmentSlot::MainHand), None);
    }
}
