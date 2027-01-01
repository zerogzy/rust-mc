//! 生物、掉落物、飞着的东西的副本。照 `ClientPacketListener` 的 `handleAddEntity`、`handleMoveEntity`、
//! `handleSetEntityData`、`handleTakeItemEntity`（openspec 变更 entity-sync D2～D5）。
//! 画法拿到的仍是 [`Mob`]、[`ItemEntity`]、[`Shot`]，画面用不到的字段是默认值。

use crate::game::drops::ItemEntity;
use glam::DVec3;
use protocol::game::entity::*;
use protocol::game::types::InteractionHand;
use protocol::{CodecError, Received};
use server::sync::entity::{Class, Value, read, unwire};
use server::sync::flight::{self, Fly};
use server::sync::item;
use sim::border::Bounds;
use sim::collide::Blocks;
use sim::commands::EntityId;
use sim::mob::shown::{Items, blank, coast};
use sim::mob::{Kind, Mob, Shot, Tie};
use std::collections::VecDeque;

/// 被捡起以后飞向玩家几刻（`ItemPickupParticle.LIFE_TIME`）。
const PICKUP: u32 = 3;

/// 从一个实体看出去。
#[derive(Clone, Copy, Debug)]
pub struct Gaze {
    /// 这一刻走完时脚在哪。
    pub now: DVec3,
    /// 这一帧的眼睛。
    pub eye: DVec3,
    /// 偏航、俯仰，这一刻走完时的。
    pub turn: (f32, f32),
}

/// 一批包收完是在什么时候。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Beat {
    /// 走完了一刻。
    Tick,
    /// 两刻之间，服务端和这边在同一条线程上：是补发的，当场放。
    Patch,
    /// 两刻之间，服务端按自己的钟走：到的就是它走的一刻，留到这边下一刻放，动作才算得出来。
    Apart,
}

/// 一份包一步的（单人），攒到这么多步才放快。和原版生物的更新间隔一样长。
const CUSHION: usize = 3;

/// 收到的、还没放进实体里的位置。一刻的包收齐了再放（[`Entities::settle`]）：动作要照这一刻的全部状态算。
pub(super) struct Body {
    pub(super) pos: DVec3,
    /// 身体、头、俯仰。
    pub(super) turn: [f32; 3],
    pub(super) on_ground: bool,
    /// 这次刚出现：已经是这一刻走完的样子，不再走。
    pub(super) fresh: bool,
    /// 收到了还没放的，一刻放一步：服务端隔几刻才发一次，动作要照每一刻的位置算（openspec 变更 interest-management D2）。
    path: VecDeque<(DVec3, [f32; 2], bool)>,
    /// `path` 的头一步从哪走起、下一刻走到它的几分之几（超过 1 的走进后面几步），一刻走几步
    /// （`SteppedInterpolationHandler` 的 `lastStepPosRot`、`currentStepTicks`、`interpolationSpeed`）。
    from: (DVec3, [f32; 2]),
    along: f32,
    speed: f32,
    /// 一个包最多带过几步，就是服务端隔几刻发一次。
    span: usize,
    /// 头往哪转、还要几刻转到（`LivingEntity.lerpHeadTo`）。
    head: (f32, usize),
}

impl Body {
    fn new(pos: DVec3, turn: [f32; 3], on_ground: bool) -> Body {
        Body { pos, turn, on_ground, fresh: true, path: VecDeque::new(), from: (pos, [turn[0], turn[2]]), along: 1.0, speed: 1.0, span: 1, head: (turn[1], 0) }
    }

    /// 收到一段路。朝向只有走完时的，中间几步匀着转。
    fn push(&mut self, position: &PositionPath, y_rot: f32, x_rot: f32, on_ground: bool) {
        let line;
        let steps = match position {
            PositionPath::Linear(p) => {
                line = [PositionStep { position: *p, tick_offset: 1 }];
                &line[..]
            }
            PositionPath::Stepped(s) => s,
        };
        self.span = self.span.max(steps.len());
        if self.path.is_empty() {
            (self.from, self.along, self.speed) = ((self.pos, [self.turn[0], self.turn[2]]), 1.0, 1.0);
        }
        let [y, x] = self.path.back().map_or([self.turn[0], self.turn[2]], |s| s.1);
        for (i, s) in steps.iter().enumerate() {
            // 最后一步用原数，不留舍入误差
            let turn = if i + 1 == steps.len() {
                [y_rot, x_rot]
            } else {
                let t = (i + 1) as f32 / steps.len() as f32;
                [y + wrap(y_rot - y) * t, x + (x_rot - x) * t]
            };
            self.path.push_back((s.position.into(), turn, on_ground));
        }
    }

    /// 刚出现，或者收到了位置还没放。
    fn waiting(&self) -> bool {
        self.fresh || !self.path.is_empty()
    }

    fn look(&mut self, y: f32) {
        self.head = (y, self.span);
    }

    /// 走一刻（`SteppedInterpolationHandler.doInterpolate`）。攒着的不多时一刻正好一步；服务端的包晚到、几份一起来，
    /// 就放快一点追上，不跳过中间的位置。
    /// 有意和原版不同的一处（用户 2026-12-29 同意）：几刻一份包的，多留一刻（50 毫秒）不追。原版追到一刻不剩，包再晚一点就停一下、又追，停停走走；
    /// 不拍图量过，匀速疾跑的人有两成多的刻走得不一样远。
    fn walk(&mut self) {
        if !self.path.is_empty() {
            while self.along >= 1.0
                && let Some((pos, turn, on_ground)) = self.path.pop_front()
            {
                self.along -= 1.0;
                self.from = (pos, turn);
                (self.pos, [self.turn[0], self.turn[2]], self.on_ground) = (pos, turn, on_ground);
            }
            if self.along > 0.0
                && let Some((pos, [y, x], _)) = self.path.front()
            {
                let (at, [y0, x0]) = self.from;
                self.pos = at.lerp(*pos, self.along as f64);
                (self.turn[0], self.turn[2]) = (y0 + wrap(y - y0) * self.along, x0 + (x - x0) * self.along);
            }
            // `InterpolationData.advance`
            let left = self.path.len() as f32 + 1.0 - self.along;
            let (every, spare) = if self.span == 1 { (CUSHION as f32, 0.0) } else { (self.span as f32, 1.0) };
            self.speed += (((left - spare) / every).max(1.0) - self.speed) / every;
            if self.speed >= left {
                self.speed = 1.0;
                self.along += left;
            } else {
                self.along += self.speed;
            }
        }
        let (to, left) = &mut self.head;
        match *left {
            0 => {}
            1 => (self.turn[1], *left) = (*to, 0),
            n => {
                self.turn[1] += wrap(*to - self.turn[1]) / n as f32;
                *left -= 1;
            }
        }
    }

    /// 一次放完。
    fn finish(&mut self) {
        while !self.path.is_empty() || self.head.1 > 0 {
            self.walk();
        }
    }

    /// 一批包收完，放出这一刻该在的地方。两刻之间补发的当场放（[`Beat::Patch`]），别的等下一刻。
    pub(super) fn settle(&mut self, beat: Beat) {
        if self.fresh || (beat == Beat::Patch && self.span == 1) {
            self.finish();
        } else if beat == Beat::Tick {
            self.walk();
        }
    }
}

/// 收到过速度的自己走（openspec 变更 net-entity-pace）；单人的每刻都收位置，不自己走。
#[derive(Clone, Copy, Default)]
pub(super) struct Glide {
    pub(super) on: bool,
    /// 这一刻已经自己走过了。
    pub(super) went: bool,
}

impl Glide {
    /// 没收到新位置的，一批包收完：走过一刻却没有自己走的（世界停着、正被捡起）留在原地。
    pub(super) fn rest(&mut self, ticked: bool, pos: DVec3, old: &mut DVec3) {
        if ticked && !std::mem::take(&mut self.went) {
            *old = pos;
        }
    }
}

/// 掉落物的。
#[derive(Default)]
struct DropState {
    /// 停着没走。
    halted: bool,
    glide: Glide,
}

/// 角度差收到 ±180 度。
fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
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
    drops: List<ItemEntity, DropState>,
    shots: List<Shot, Glide>,
    /// 刚失效的药箭：在哪、什么颜色，等着冒粒子。
    spent: Vec<(DVec3, u32)>,
    /// 刚被捡走的在哪，放声音用；画面取走就清空。
    pub taken: Vec<DVec3>,
    pub people: super::player::People,
    pub mounts: super::mount::Mounts,
    /// 最近收到的是生物的第几刻。
    tick: u32,
    /// 画面从第几刻插值到第几刻。
    span: [u32; 2],
}

impl Entities {
    /// 画面上的生物在服务器的第几刻；`pt` = 往下一刻走了几分之几。服务器没说过（单人）是 0。
    pub fn shown(&self, pt: f32) -> f64 {
        let [from, to] = self.span.map(f64::from);
        // 位置隔几刻发一次的，一刻放一步，比收到的晚一个间隔少一刻
        let late = self.mobs.bodies.iter().map(|b| b.span - 1).max().unwrap_or(0);
        (from + (to - from) * pt as f64 - late as f64).max(0.0)
    }

    pub fn mobs(&self) -> &[Mob] {
        &self.mobs.of
    }

    pub fn drops(&self) -> &[ItemEntity] {
        &self.drops.of
    }

    /// 箭走一刻自己的事：扎着的抖动少一刻；药箭这一刻冒的（`Arrow.tick`、`handleEntityEvent`）交给 `f`：在哪、什么颜色、几个。
    pub fn tick_arrows(&mut self, mut f: impl FnMut(DVec3, u32, u32)) {
        self.spent.drain(..).for_each(|(p, c)| f(p, c, 20));
        for s in &mut self.shots.of {
            let Some(a) = s.arrow.as_mut() else { continue };
            // 刚扎进去的那一刻不减
            if !a.in_ground || a.ground > 0 {
                a.shake = a.shake.saturating_sub(1);
            }
            let n = if a.in_ground { (a.ground % 5 == 0) as u32 } else { 2 };
            a.ground = if a.in_ground { a.ground.wrapping_add(1) } else { 0 };
            // `custom_color` 没写最高 8 位的，粒子是全透明的
            if n > 0 && a.color != -1 && a.color as u32 >> 24 != 0 {
                f(s.pos, a.color as u32, n);
            }
        }
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots.of
    }

    /// 编号 → 哪一只。
    pub fn mob(&self, id: u32) -> Option<&Mob> {
        self.mobs.find(id).ok().map(|i| &self.mobs.of[i])
    }

    /// 这个实体在哪、从哪看、朝哪看；手里没有它是 None。
    pub fn gaze(&self, id: EntityId, pt: f64) -> Option<Gaze> {
        match id {
            EntityId::Mob(n) => self.mob(n).map(|m| Gaze { now: m.pos, eye: m.eye_at(pt), turn: (m.head, m.pitch) }),
            EntityId::Player(n) => {
                let p = &self.people.list().iter().find(|p| p.id == n)?.player;
                Some(Gaze { now: p.pos, eye: p.pos_at(pt) + DVec3::Y * p.eye_height_at(pt as f32) as f64, turn: (p.y_rot, p.x_rot) })
            }
            // 掉落物高 0.25
            EntityId::Item(n) => self.drops.find(n).ok().map(|i| &self.drops.of[i]).map(|d| Gaze { now: d.pos, eye: d.old.lerp(d.pos, pt) + DVec3::Y * 0.25 * 0.85, turn: (0.0, 0.0) }),
            EntityId::Thing(_) => None,
        }
    }

    pub fn tick(&mut self) {
        self.people.tick();
        for (m, items) in self.mobs.of.iter().zip(&mut self.mobs.states) {
            coast(m.kind, items);
        }
        let mut done = Vec::new();
        for (d, state) in self.drops.of.iter_mut().zip(&self.drops.states) {
            match &mut d.picked {
                Some(t) => {
                    *t += 1;
                    if *t >= PICKUP {
                        done.push(d.id);
                    }
                }
                None => d.age += !state.halted as u32,
            }
        }
        done.into_iter().for_each(|id| self.drops.remove(id));
    }

    /// 一刻的包收完、[`Self::settle`] 之前：没收到新位置的掉落物和飞着的自己走一刻，和服务端算的一样。
    pub fn fly(&mut self, w: &impl Blocks, border: &Bounds) {
        for ((d, b), s) in self.drops.of.iter_mut().zip(&self.drops.bodies).zip(&mut self.drops.states) {
            if s.glide.on && !b.waiting() && d.picked.is_none() {
                Fly::replay(d, w, border);
                s.glide.went = true;
            }
        }
        for ((s, b), glide) in self.shots.of.iter_mut().zip(&self.shots.bodies).zip(&mut self.shots.states) {
            if glide.on && !b.waiting() {
                Fly::replay(s, w, border);
                glide.went = true;
            }
        }
    }

    /// 一批包收完。`ticked` = 走完了一刻，不是两刻之间补发的。
    pub fn settle(&mut self, ticked: bool) {
        self.place(if ticked { Beat::Tick } else { Beat::Patch });
    }

    /// 两刻之间一批包收完，服务端按自己的钟走（在自己的线程上，或者在网络那头）。
    pub fn settle_apart(&mut self) {
        self.place(Beat::Apart);
    }

    fn place(&mut self, beat: Beat) {
        let ticked = beat == Beat::Tick;
        self.people.settle(beat);
        // 一刻里可能没收到新的，也可能一下收到两刻。头一次收到、换了一群从头数时没有上一刻
        let from = if ticked { self.span[1] } else { self.span[0] };
        self.span = [if from == 0 || from > self.tick { self.tick } else { from }, self.tick];
        for ((m, b), items) in self.mobs.of.iter_mut().zip(&mut self.mobs.bodies).zip(&self.mobs.states) {
            m.show(items);
            b.settle(beat);
            // 自己驾驶的照自己算的
            let own = self.mounts.driving.as_ref().filter(|d| d.id == m.id);
            let (pos, on_ground) = own.map_or((b.pos, b.on_ground), |d| (d.pos, d.on_ground));
            if ticked && !b.fresh {
                m.limbs(pos, on_ground);
            } else {
                (m.pos, m.on_ground) = (pos, on_ground);
            }
            if b.fresh {
                m.old = m.pos;
            }
            [m.yaw, m.head, m.pitch] = own.map_or(b.turn, |d| [d.yaw, d.head, b.turn[2]]);
            if ticked {
                m.hold_head();
            }
            b.fresh = false;
        }
        // 骑着的跟着坐骑，不照自己收到的位置，两者插值才不错开
        for (id, who) in self.mounts.pairs() {
            if let (Ok(i), Some(p)) = (self.mobs.find(id), self.people.get(who)) {
                let m = &self.mobs.of[i];
                let up = DVec3::Y * m.kind.seat();
                (p.player.pos, p.player.old_pos) = (m.pos + up, m.old + up);
            }
        }
        for ((d, b), s) in self.drops.of.iter_mut().zip(&mut self.drops.bodies).zip(&mut self.drops.states) {
            if s.glide.on && !b.waiting() {
                s.glide.rest(ticked, d.pos, &mut d.old);
            } else {
                (d.old, d.pos) = step(d.old, d.pos, b, beat);
                d.on_ground = b.on_ground;
            }
        }
        for ((s, b), glide) in self.shots.of.iter_mut().zip(&mut self.shots.bodies).zip(&mut self.shots.states) {
            if glide.on && !b.waiting() {
                glide.rest(ticked, s.pos, &mut s.old);
            } else {
                let fresh = b.fresh;
                (s.old, s.pos) = step(s.old, s.pos, b, beat);
                if !glide.on {
                    s.follow([b.turn[0], b.turn[2]], b.on_ground, fresh, ticked);
                }
            }
        }
    }

    fn body(&mut self, id: i32) -> Option<&mut Body> {
        match unwire(id) {
            (Class::Mob, id) => self.mobs.find(id).ok().map(|i| &mut self.mobs.bodies[i]),
            (Class::Drop, id) => self.drops.find(id).ok().map(|i| &mut self.drops.bodies[i]),
            (Class::Shot, id) => self.shots.find(id).ok().map(|i| &mut self.shots.bodies[i]),
            // 物件归 `replica::object`，展示实体归 `replica::display`
            (Class::Object | Class::Knot | Class::Display, _) => None,
            (Class::Player, id) => self.people.get(id).map(|p| &mut p.body),
        }
    }

    fn shift(&mut self, id: i32, delta: [f64; 3], turn: Option<(f32, f32)>, on_ground: bool) {
        let Some(b) = self.body(id) else { return };
        b.finish();
        b.pos += DVec3::from(delta);
        if let Some((y, x)) = turn {
            (b.turn[0], b.turn[2]) = (y, x);
        }
        b.on_ground = on_ground;
    }

    /// 认不认这个包。
    pub fn packet(&mut self, p: &Received) -> bool {
        if self.mounts.packet(p) {
            return true;
        }
        if let Some(p) = p.get::<ClientboundMoveEntityPosRot>() {
            self.shift(p.entity_id, p.delta, Some((p.y_rot, p.x_rot)), p.on_ground);
        } else if let Some(p) = p.get::<ClientboundMoveEntityPos>() {
            self.shift(p.entity_id, p.delta, None, p.on_ground);
        } else if let Some(p) = p.get::<ClientboundMoveEntityRot>() {
            self.shift(p.entity_id, [0.0; 3], Some((p.y_rot, p.x_rot)), p.on_ground);
        } else if let Some(p) = p.get::<ClientboundRotateHead>() {
            if let Some(b) = self.body(p.entity_id) {
                // 收到的在 ±180 以内；挑离现在最近的一圈，转过去时数接得上
                b.look(b.turn[1] + wrap(p.y_head_rot - b.turn[1]));
            }
        } else if let Some(p) = p.get::<ClientboundSetEntityData>() {
            for v in &p.packed_items {
                if let Err(e) = self.data(p.id, v) {
                    eprintln!("实体 {} 的状态读不出来：{e}", p.id);
                }
            }
        } else if let Some(p) = p.get::<ClientboundEntityPositionSync>() {
            if let Some(b) = self.body(p.id) {
                b.push(&p.position, p.y_rot, p.x_rot, p.on_ground);
            }
        } else if let Some(p) = p.get::<ClientboundMobTick>() {
            self.tick = p.tick;
        } else if let Some(p) = p.get::<ClientboundAddEntity>() {
            self.add(p);
        } else if let Some(p) = p.get::<ClientboundRemoveEntities>() {
            for id in &p.entity_ids {
                match unwire(*id) {
                    (Class::Mob, id) => {
                        self.mobs.remove(id);
                        self.mounts.gone(id);
                    }
                    (Class::Drop, id) => self.drops.remove(id),
                    (Class::Shot, id) => self.shots.remove(id),
                    (Class::Object | Class::Knot | Class::Display, _) => {}
                    (Class::Player, id) => self.people.remove(id),
                }
            }
        } else if let Some(p) = p.get::<protocol::game::misc::ClientboundSwingAnimation>() {
            if let (Class::Player, id) = unwire(p.entity_id)
                && let Some(who) = self.people.get(id)
            {
                who.swing.start_for(p.animation.duration.max(1) as u32, p.hand == InteractionHand::OffHand);
            }
        } else if let Some(p) = p.get::<ClientboundSyncAttachments>() {
            if let (Class::Player, id) = unwire(p.entity_id) {
                self.people.attach(id, p);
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
        let body = Body::new(pos, [p.y_rot, p.y_head_rot, p.x_rot], p.data != 0);
        match unwire(p.id) {
            (Class::Mob, _) if p.ty as usize >= Kind::count() => eprintln!("没有编号是 {} 的生物种类", p.ty),
            (Class::Mob, id) => self.mobs.put(Mob::replica(id, Kind::from_index(p.ty as usize), pos, p.y_rot, p.y_head_rot, p.x_rot), body, blank()),
            // 是什么物品跟着在 `set_entity_data` 里
            (Class::Drop, id) => self.drops.put(ItemEntity::replica(id, pos, sim::item::Stack::new(world::AIR, 0), 0), body, DropState::default()),
            (Class::Shot, id) => {
                let item = p.data as u32;
                let s = if p.ty == item::ARROW { Shot::arrow_replica(id, pos, item, p.y_rot, p.x_rot) } else { Shot::replica(id, pos, item) };
                // `data` 是哪种物品，不是着没着地
                self.shots.put(s, Body { on_ground: false, ..body }, Glide::default());
            }
            (Class::Object | Class::Knot | Class::Display, _) => {}
            (Class::Player, id) => self.people.add(id, p, body),
        }
    }

    fn data(&mut self, id: i32, v: &DataValue) -> Result<(), CodecError> {
        if v.serializer == DataValue::LARGE_ITEM {
            match unwire(id) {
                (Class::Shot, _) => return Err(CodecError::new("飞行状态不能带大物品")),
                (Class::Drop, _) if v.id != item::STACK => return Err(CodecError::new("掉落物的这个状态不能带大物品")),
                _ => {}
            }
        }
        match unwire(id) {
            (Class::Mob, id) => {
                let Ok(i) = self.mobs.find(id) else { return Ok(()) };
                match read(v)? {
                    Value::Item(k, d) => {
                        if let (sim::mob::shown::item::SPUR, sim::mob::shown::Datum::Int(n @ 1..), Some(m)) = (k, &d, self.mounts.driving.as_mut().filter(|m| m.id == id)) {
                            m.boosted(*n as u16);
                        }
                        self.mobs.states[i][k] = d;
                    }
                    Value::Start(x) => self.mobs.of[i].set_start(x),
                    Value::ModData(b) => self.mobs.of[i].read_mod_data(&b),
                    Value::Head(y) => self.mobs.bodies[i].look(y),
                }
            }
            (Class::Drop, id) => {
                let Ok(i) = self.drops.find(id) else { return Ok(()) };
                match v.id {
                    item::STACK => self.drops.of[i].stack = server::stack::read(&item::read_stack(v)?)?.ok_or_else(|| CodecError::new("掉落物是空的"))?,
                    item::AGE => self.drops.of[i].age = item::read_int(v)?,
                    item::HALTED => self.drops.states[i].halted = item::read_int(v)? != 0,
                    item::MOTION => {
                        let (vel, count) = flight::read(v)?;
                        (self.drops.of[i].delta, self.drops.of[i].tick_count) = (vel, count as u32);
                        self.drops.states[i].glide.on = true;
                    }
                    n => return Err(CodecError(format!("掉落物没有第 {n} 项状态"))),
                }
            }
            (Class::Shot, id) => {
                let Ok(i) = self.shots.find(id) else { return Ok(()) };
                if v.id == item::SHOT_FIRE {
                    let on = item::read_int(v)? != 0;
                    if let Some(a) = self.shots.of[i].arrow.as_mut() {
                        a.fire = on as i16;
                    }
                    return Ok(());
                }
                if v.id == item::SHOT_COLOR {
                    let (color, pos) = (item::read_int(v)? as i32, self.shots.of[i].pos);
                    if let Some(a) = self.shots.of[i].arrow.as_mut() {
                        // 颜色没了 = 扎得太久药失效了（`Arrow.handleEntityEvent` 的 0）
                        if a.color != -1 && color == -1 {
                            self.spent.push((pos, a.color as u32));
                        }
                        a.color = color;
                    }
                    return Ok(());
                }
                if v.id != item::SHOT_MOTION {
                    return Err(CodecError(format!("扔出去的没有第 {} 项状态", v.id)));
                }
                let (vel, stuck) = flight::read(v)?;
                self.shots.of[i].vel = vel;
                let fresh = self.shots.bodies[i].fresh;
                self.shots.of[i].land(stuck != 0, fresh);
                self.shots.states[i].on = true;
            }
            (Class::Object | Class::Knot | Class::Display, _) => {}
            (Class::Player, id) => self.people.data(id, v)?,
        }
        Ok(())
    }
}

/// 掉落物、飞着的东西走一刻：(上一刻, 现在) 的位置。
fn step(old: DVec3, pos: DVec3, b: &mut Body, beat: Beat) -> (DVec3, DVec3) {
    b.settle(beat);
    match (std::mem::take(&mut b.fresh), beat == Beat::Tick) {
        (true, _) => (b.pos, b.pos),
        (_, true) => (pos, b.pos),
        (_, false) => (old, b.pos),
    }
}
