//! 生物、掉落物、飞着的东西、奶桶的副本。照 `ClientPacketListener` 的 `handleAddEntity`、`handleMoveEntity`、
//! `handleSetEntityData`、`handleTakeItemEntity`（openspec 变更 entity-sync D2～D5）。
//! 画法拿到的仍是 [`Mob`]、[`ItemEntity`]、[`Shot`]，画面用不到的字段是默认值。

use super::items::Items as Stacks;
use crate::game::drops::ItemEntity;
use glam::DVec3;
use protocol::game::entity::*;
use protocol::{CodecError, Received};
use server::sync::entity::{Class, Value, read, unwire};
use server::sync::item;
use sim::mob::farm::Pail;
use sim::mob::shown::{Items, blank, coast};
use sim::mob::{Kind, Mob, Shot, Tie};

/// 被捡起以后飞向玩家几刻（`ItemPickupParticle.LIFE_TIME`）。
const PICKUP: u32 = 3;

/// 收到的、还没放进实体里的位置。一刻的包收齐了再放（[`Entities::settle`]）：动作要照这一刻的全部状态算。
pub(super) struct Body {
    pub(super) pos: DVec3,
    /// 身体、头、俯仰。
    pub(super) turn: [f32; 3],
    pub(super) on_ground: bool,
    /// 这次刚出现：已经是这一刻走完的样子，不再走。
    pub(super) fresh: bool,
}

trait Own {
    fn own(&self) -> u32;
}
impl Own for Mob {
    fn own(&self) -> u32 {
        self.id
    }
}
impl Own for ItemEntity {
    fn own(&self) -> u32 {
        self.id
    }
}
impl Own for Shot {
    fn own(&self) -> u32 {
        self.id
    }
}
impl Own for Pail {
    fn own(&self) -> u32 {
        self.id
    }
}

/// 一类实体，按编号排；三个数组一一对应。
struct List<T, S> {
    of: Vec<T>,
    bodies: Vec<Body>,
    states: Vec<S>,
}

impl<T, S> Default for List<T, S> {
    fn default() -> Self {
        Self { of: Vec::new(), bodies: Vec::new(), states: Vec::new() }
    }
}

impl<T: Own, S> List<T, S> {
    fn find(&self, id: u32) -> Result<usize, usize> {
        self.of.binary_search_by_key(&id, T::own)
    }

    fn put(&mut self, it: T, body: Body, state: S) {
        match self.find(it.own()) {
            Ok(i) => (self.of[i], self.bodies[i], self.states[i]) = (it, body, state),
            Err(i) => {
                self.of.insert(i, it);
                self.bodies.insert(i, body);
                self.states.insert(i, state);
            }
        }
    }

    fn remove(&mut self, id: u32) {
        if let Ok(i) = self.find(id) {
            self.of.remove(i);
            self.bodies.remove(i);
            self.states.remove(i);
        }
    }
}

#[derive(Default)]
pub struct Entities {
    mobs: List<Mob, Items>,
    /// 状态是"停着没走"。
    drops: List<ItemEntity, bool>,
    shots: List<Shot, ()>,
    pails: List<Pail, ()>,
    /// 刚被捡走的在哪，放声音用；画面取走就清空。
    pub taken: Vec<DVec3>,
    pub people: super::player::People,
    /// 最近收到的是生物的第几刻。
    tick: u32,
    /// 画面从第几刻插值到第几刻。
    span: [u32; 2],
}

impl Entities {
    /// 画面上的生物在服务器的第几刻；`pt` = 往下一刻走了几分之几。服务器没说过（单人）是 0。
    pub fn shown(&self, pt: f32) -> f64 {
        let [from, to] = self.span.map(f64::from);
        from + (to - from) * pt as f64
    }

    pub fn mobs(&self) -> &[Mob] {
        &self.mobs.of
    }

    pub fn drops(&self) -> &[ItemEntity] {
        &self.drops.of
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots.of
    }

    pub fn pails(&self) -> &[Pail] {
        &self.pails.of
    }

    /// 编号 → 哪一只。
    pub fn mob(&self, id: u32) -> Option<&Mob> {
        self.mobs.find(id).ok().map(|i| &self.mobs.of[i])
    }

    pub fn tick(&mut self) {
        self.people.tick();
        for (m, items) in self.mobs.of.iter().zip(&mut self.mobs.states) {
            coast(m.kind, items);
        }
        let mut done = Vec::new();
        for (d, halted) in self.drops.of.iter_mut().zip(&self.drops.states) {
            match &mut d.picked {
                Some(t) => {
                    *t += 1;
                    if *t >= PICKUP {
                        done.push(d.id);
                    }
                }
                None => d.age += !halted as u32,
            }
        }
        done.into_iter().for_each(|id| self.drops.remove(id));
        for p in &mut self.pails.of {
            p.spilt = p.spilt.saturating_add((p.spilt > 0) as u16);
        }
    }

    /// 一批包收完。`ticked` = 走完了一刻，不是两刻之间补发的。
    pub fn settle(&mut self, ticked: bool) {
        self.people.settle(ticked);
        // 一刻里可能没收到新的，也可能一下收到两刻。头一次收到、换了一群从头数时没有上一刻
        let from = if ticked { self.span[1] } else { self.span[0] };
        self.span = [if from == 0 || from > self.tick { self.tick } else { from }, self.tick];
        for ((m, b), items) in self.mobs.of.iter_mut().zip(&mut self.mobs.bodies).zip(&self.mobs.states) {
            m.show(items);
            if ticked && !b.fresh {
                m.limbs(b.pos, b.on_ground);
            } else {
                (m.pos, m.on_ground) = (b.pos, b.on_ground);
            }
            if b.fresh {
                m.old = m.pos;
            }
            [m.yaw, m.head, m.pitch] = b.turn;
            b.fresh = false;
        }
        for (d, b) in self.drops.of.iter_mut().zip(&mut self.drops.bodies) {
            (d.old, d.pos) = step(d.old, d.pos, b, ticked);
            d.on_ground = b.on_ground;
        }
        for (s, b) in self.shots.of.iter_mut().zip(&mut self.shots.bodies) {
            (s.old, s.pos) = step(s.old, s.pos, b, ticked);
        }
        for (p, b) in self.pails.of.iter_mut().zip(&mut self.pails.bodies) {
            (p.old, p.pos) = step(p.old, p.pos, b, ticked);
        }
    }

    fn body(&mut self, id: i32) -> Option<&mut Body> {
        match unwire(id) {
            (Class::Mob, id) => self.mobs.find(id).ok().map(|i| &mut self.mobs.bodies[i]),
            (Class::Drop, id) => self.drops.find(id).ok().map(|i| &mut self.drops.bodies[i]),
            (Class::Shot, id) => match self.shots.find(id) {
                Ok(i) => Some(&mut self.shots.bodies[i]),
                Err(_) => self.pails.find(id).ok().map(|i| &mut self.pails.bodies[i]),
            },
            // 物件归 `replica::object`
            (Class::Object, _) => None,
            (Class::Player, id) => self.people.get(id).map(|p| &mut p.body),
        }
    }

    fn shift(&mut self, id: i32, delta: [f64; 3], turn: Option<(f32, f32)>, on_ground: bool) {
        let Some(b) = self.body(id) else { return };
        b.pos += DVec3::from(delta);
        if let Some((y, x)) = turn {
            (b.turn[0], b.turn[2]) = (y, x);
        }
        b.on_ground = on_ground;
    }

    /// 认不认这个包。
    pub fn packet(&mut self, p: &Received, stacks: &mut Stacks) -> bool {
        if let Some(p) = p.get::<ClientboundMoveEntityPosRot>() {
            self.shift(p.entity_id, p.delta, Some((p.y_rot, p.x_rot)), p.on_ground);
        } else if let Some(p) = p.get::<ClientboundMoveEntityPos>() {
            self.shift(p.entity_id, p.delta, None, p.on_ground);
        } else if let Some(p) = p.get::<ClientboundMoveEntityRot>() {
            self.shift(p.entity_id, [0.0; 3], Some((p.y_rot, p.x_rot)), p.on_ground);
        } else if let Some(p) = p.get::<ClientboundRotateHead>() {
            if let Some(b) = self.body(p.entity_id) {
                b.turn[1] = p.y_head_rot;
            }
        } else if let Some(p) = p.get::<ClientboundSetEntityData>() {
            for v in &p.packed_items {
                if let Err(e) = self.data(p.id, v, stacks) {
                    eprintln!("实体 {} 的状态读不出来：{e}", p.id);
                }
            }
        } else if let Some(p) = p.get::<ClientboundEntityPositionSync>() {
            if let Some(b) = self.body(p.id) {
                if let Some(at) = p.position.end_position() {
                    b.pos = at.into();
                }
                (b.turn[0], b.turn[2], b.on_ground) = (p.y_rot, p.x_rot, p.on_ground);
            }
        } else if let Some(p) = p.get::<ClientboundMobTick>() {
            self.tick = p.tick;
        } else if let Some(p) = p.get::<ClientboundAddEntity>() {
            self.add(p);
        } else if let Some(p) = p.get::<ClientboundRemoveEntities>() {
            for id in &p.entity_ids {
                match unwire(*id) {
                    (Class::Mob, id) => self.mobs.remove(id),
                    (Class::Drop, id) => self.drops.remove(id),
                    (Class::Shot, id) => {
                        self.shots.remove(id);
                        self.pails.remove(id);
                    }
                    (Class::Object, _) => {}
                    (Class::Player, id) => self.people.remove(id),
                }
            }
        } else if let Some(p) = p.get::<protocol::game::misc::ClientboundSwingAnimation>() {
            if let (Class::Player, id) = unwire(p.entity_id)
                && let Some(who) = self.people.get(id)
            {
                who.swing.start_for(p.animation.duration.max(1) as u32);
            }
        } else if let Some(p) = p.get::<ClientboundTakeItemEntity>() {
            if let (Class::Drop, id) = unwire(p.item_id)
                && let Ok(i) = self.drops.find(id)
            {
                self.drops.of[i].picked = Some(0);
                self.taken.push(self.drops.of[i].pos);
            }
        } else if let Some(p) = p.get::<ClientboundSetEntityLink>() {
            if let (Class::Mob, id) = unwire(p.source_id)
                && let Ok(i) = self.mobs.find(id)
            {
                self.mobs.of[i].leash = match (p.dest_id, unwire(p.dest_id)) {
                    (0, _) => None,
                    (_, (Class::Player, id)) => Some(Tie::Hand(id)),
                    (_, (_, id)) => Some(Tie::Mob(id)),
                };
            }
        } else {
            return false;
        }
        true
    }

    fn add(&mut self, p: &ClientboundAddEntity) {
        let pos: DVec3 = p.pos.into();
        let body = Body { pos, turn: [p.y_rot, p.y_head_rot, p.x_rot], on_ground: p.data != 0, fresh: true };
        match unwire(p.id) {
            (Class::Mob, _) if p.ty as usize >= Kind::count() => eprintln!("没有编号是 {} 的生物种类", p.ty),
            (Class::Mob, id) => self.mobs.put(Mob::replica(id, Kind::from_index(p.ty as usize), pos, p.y_rot, p.y_head_rot, p.x_rot), body, blank()),
            // 是什么物品跟着在 `set_entity_data` 里
            (Class::Drop, id) => self.drops.put(ItemEntity::replica(id, pos, sim::item::Stack::new(world::AIR, 0), 0), body, false),
            (Class::Shot, id) if p.ty == item::PAIL => self.pails.put(Pail { id, ..Pail::new(pos, 0) }, body, ()),
            (Class::Shot, id) => self.shots.put(Shot::replica(id, pos, p.data as u32), body, ()),
            (Class::Object, _) => {}
            (Class::Player, id) => self.people.add(id, p, body),
        }
    }

    fn data(&mut self, id: i32, v: &DataValue, stacks: &mut Stacks) -> Result<(), CodecError> {
        match unwire(id) {
            (Class::Mob, id) => {
                let Ok(i) = self.mobs.find(id) else { return Ok(()) };
                match read(v)? {
                    Value::Item(k, d) => self.mobs.states[i][k] = d,
                    Value::Start(x) => self.mobs.of[i].set_start(x),
                    Value::ModData(b) => self.mobs.of[i].read_mod_data(&b),
                    Value::Head(y) => self.mobs.bodies[i].turn[1] = y,
                }
            }
            (Class::Drop, id) => {
                let Ok(i) = self.drops.find(id) else { return Ok(()) };
                match v.id {
                    item::STACK => self.drops.of[i].stack = stacks.read(&item::read_stack(v)?)?.ok_or_else(|| CodecError::new("掉落物是空的"))?,
                    item::AGE => self.drops.of[i].age = item::read_int(v)?,
                    item::HALTED => self.drops.states[i] = item::read_int(v)? != 0,
                    n => return Err(CodecError(format!("掉落物没有第 {n} 项状态"))),
                }
            }
            (Class::Shot, id) => {
                let Ok(i) = self.pails.find(id) else { return Ok(()) };
                match v.id {
                    item::MILK => self.pails.of[i].milk = item::read_int(v)? as u8,
                    item::SPILT => self.pails.of[i].spilt = item::read_int(v)? as u16,
                    n => return Err(CodecError(format!("奶桶没有第 {n} 项状态"))),
                }
            }
            (Class::Object, _) => {}
            (Class::Player, id) => self.people.data(id, v, stacks)?,
        }
        Ok(())
    }
}

/// 掉落物、飞着的东西走一刻：(上一刻, 现在) 的位置。
fn step(old: DVec3, pos: DVec3, b: &mut Body, ticked: bool) -> (DVec3, DVec3) {
    match (std::mem::take(&mut b.fresh), ticked) {
        (true, _) => (b.pos, b.pos),
        (_, true) => (pos, b.pos),
        (_, false) => (old, b.pos),
    }
}
