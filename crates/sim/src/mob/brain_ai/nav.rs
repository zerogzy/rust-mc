//! 给有 `Brain` 的生物用的寻路（design.md D8）：路算好了拿在手里看，走到哪一格也看得到，会开门的穿得过门。
//!
//! 照 26.3 `ai/navigation/PathNavigation.java`、`GroundPathNavigation.java` 和 `level/pathfinder/Path.java` 的接口；
//! 展开格子的是引擎自己的 [`path::Finder`]。

use super::super::ai::{EntityRef, GoalCtx};
use super::super::path::{self, Search};
use super::super::types::Attribute;
use super::super::{Mob, is_player};
use super::memory::{self as mem, PositionTracker};
use crate::level::View;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::blocks::{flag, reg};

/// 一条路（`Path`）。走到第几格由走它的生物说，见 [`Self::next_index`]。
#[derive(Clone, Debug, PartialEq)]
pub struct NavPath {
    /// 从脚下那一格开始。
    nodes: Arc<[IVec3]>,
    target: IVec3,
    reached: bool,
}

impl NavPath {
    pub(super) fn new(nodes: Vec<IVec3>, target: IVec3, reached: bool) -> Self {
        Self { nodes: nodes.into(), target, reached }
    }

    /// 走得到目标跟前（`canReach`），不是只走到离它最近的地方。
    pub fn can_reach(&self) -> bool {
        self.reached
    }

    pub fn target(&self) -> IVec3 {
        self.target
    }

    pub fn nodes(&self) -> &[IVec3] {
        &self.nodes
    }

    pub fn end(&self) -> IVec3 {
        *self.nodes.last().expect("至少有脚下那一格")
    }

    /// `m` 走着这条路时，下一格是第几格（`getNextNodeIndex`）；走完了是 `nodes().len()`。
    fn next_index(&self, m: &Mob) -> usize {
        self.nodes.len().saturating_sub(m.path.len())
    }

    /// 正从哪一格走向哪一格；走完了是 None。
    fn step(&self, m: &Mob) -> Option<(IVec3, IVec3)> {
        let i = self.next_index(m);
        (i > 0 && i < self.nodes.len()).then(|| (self.nodes[i - 1], self.nodes[i]))
    }

    /// 路尽头那一格的底面中心，走着这条路时它就是 `Mob` 的去处。
    fn goal(&self) -> DVec3 {
        bottom_center(self.end())
    }
}

fn bottom_center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// 有 `Brain` 的生物寻路的状态（`PathNavigation` 的字段）；不进存档。
#[derive(Default)]
pub struct Nav {
    /// 最近走的一条；还在走没有看 [`Mob::following`]。
    path: Option<NavPath>,
    /// 最近一次找路选的目标（`targetPos`）和多近算到，走的不是那条路也记，重新找路时用。
    target: Option<IVec3>,
    reach: i32,
    tick: u32,
    stuck: bool,
    /// 上次看走没走动是第几刻、在哪。
    last_check: (u32, DVec3),
    /// 正要走到的一格，已经走了几刻，照速度该走几刻，上次看是哪一刻。
    node: Option<IVec3>,
    timer: i64,
    limit: f64,
    timed_at: i64,
    recomputed_at: i64,
    delayed: bool,
}

impl Nav {
    /// `resetStuckTimeout`
    fn reset_timeout(&mut self) {
        (self.node, self.timer, self.limit, self.stuck) = (None, 0, 0.0, false);
    }
}

impl Mob {
    /// 正走着的 [`NavPath`]；停下了、去处是别的办法定的是 None。
    pub(in crate::mob) fn following(&self) -> Option<&NavPath> {
        let p = self.ext.as_ref()?.nav.as_ref()?.path.as_ref()?;
        (self.goal == Some(p.goal())).then_some(p)
    }

    /// 正走着的路下一次走刻时重新找。
    pub(in crate::mob) fn recompute_later(&mut self) {
        if self.following().is_some() {
            self.nav_mut().delayed = true;
        }
    }

    fn nav_mut(&mut self) -> &mut Nav {
        self.ext_mut().nav.get_or_insert_default()
    }
}

impl GoalCtx<'_> {
    /// `GroundPathNavigation.canUpdatePath`
    fn can_update_path(&self) -> bool {
        self.m.on_ground || self.m.wet
    }

    /// `PathNavigation.tick`：身边的方块变了就重新找路，走不动了就停。路点由 `Mobs` 移动那一步去数。
    pub(in crate::mob) fn tick_navigation(&mut self) {
        self.mobs.minds = true;
        let delayed = self.m.nav_mut().delayed;
        if delayed || self.m.following().is_some_and(|p| self.blocks_changed(p)) {
            self.recompute_path();
        }
        self.m.nav_mut().tick += 1;
        if self.m.following().is_some() && self.can_update_path() {
            self.detect_stuck();
        }
    }

    /// 这一刻以前变过碰撞箱的格子里，有没有离剩下的路近的（`shouldRecomputePath`）。
    fn blocks_changed(&self, p: &NavPath) -> bool {
        let middle = (p.end().as_dvec3() + self.m.pos) / 2.0;
        let left = (p.nodes.len() - p.next_index(self.m)) as f64;
        self.mobs.shape_changes.iter().any(|q| (q.as_dvec3() + 0.5).distance_squared(middle) < left * left)
    }

    /// `PathNavigation.recomputePath`：最多 20 刻一次，不到的先记着。
    fn recompute_path(&mut self) {
        let now = self.game_time();
        let ready = self.can_update_path() && self.can_path();
        let n = self.m.nav_mut();
        if now - n.recomputed_at <= 20 || !ready {
            n.delayed = true;
            return;
        }
        let (Some(to), reach) = (n.target, n.reach) else { return };
        self.m.stop();
        let p = self.create_path(to, reach);
        let n = self.m.nav_mut();
        (n.recomputed_at, n.delayed) = (now, false);
        if let Some(p) = p {
            self.follow(&p);
        }
    }

    /// 换成走这条路，快慢不变。只有脚下那一格的等于已经走完。
    fn follow(&mut self, p: &NavPath) {
        self.m.stop();
        if p.nodes.len() >= 2 {
            self.m.path.extend(p.nodes[1..].iter().rev());
            self.m.goal = Some(p.goal());
            self.m.nav_mut().path = Some(p.clone());
        }
    }

    /// `GroundPathNavigation.getTempMobPos`；水里的照身子的高度，不找水面。
    fn nav_pos(&self) -> DVec3 {
        let p = self.m.pos;
        if self.m.wet { p } else { p.with_y((p.y + 0.5).floor()) }
    }

    /// `PathNavigation.doStuckDetection`
    fn detect_stuck(&mut self) {
        let (now, pos) = (self.game_time(), self.nav_pos());
        // Mob.getSpeed：MoveControl 上一次设的
        let speed = self.m.move_speed() * self.m.pace * self.m.effect_speed();
        let next = self.m.path.last().copied().unwrap_or_else(|| self.m.goal.expect("正走着路").floor().as_ivec3());
        let n = self.m.nav_mut();
        let mut stop = false;
        if n.tick - n.last_check.0 > 100 {
            let far = if speed >= 1.0 { speed } else { speed * speed } as f64 * 25.0;
            n.stuck = pos.distance_squared(n.last_check.1) < far * far;
            stop = n.stuck;
            n.last_check = (n.tick, pos);
        }
        if !stop {
            if n.node == Some(next) {
                n.timer += now - n.timed_at;
            } else {
                // 换了一格不清 timer，照原版
                n.node = Some(next);
                n.limit = if speed > 0.0 { pos.distance(bottom_center(next)) / speed as f64 * 20.0 } else { 0.0 };
            }
            if n.limit > 0.0 && n.timer as f64 > n.limit * 3.0 {
                n.reset_timeout();
                stop = true;
            }
            n.timed_at = now;
        }
        if stop {
            self.m.stop();
        }
    }

    /// 这一刻还能不能找路：所有有 `Brain` 的生物每刻一共只展开有限个格子。不能时等下一刻，不等于走不到。
    pub fn can_path(&self) -> bool {
        self.mobs.finder.brain_budget > 0
    }

    /// `PathNavigation.createPath(BlockPos, reachRange)`：离目标 `reach` 格（曼哈顿距离）以内算走得到。
    /// 目标悬空的落到下面的地上，在实心方块里的升到上面。目标的区块没加载、身子不在地上也不在水里时是 None。
    /// 正走着去同一个目标的路时，给的就是那一条。
    /// 不看这一刻的份额（[`Self::can_path`]），原版也不限；一刻里可能有许多只要找的，自己先问。
    pub fn create_path(&mut self, to: IVec3, reach: i32) -> Option<NavPath> {
        if !self.w.0.loaded(to.x >> 4, to.z >> 4) {
            return None;
        }
        let to = self.surface(to);
        self.create_path_any(&[to], reach)
    }

    /// `PathNavigation.createPath(Set<BlockPos>, reachRange)`：这些目标里走得到的，路最短的那个；都走不到时是离得最近的。
    pub fn create_path_any(&mut self, to: &[IVec3], reach: i32) -> Option<NavPath> {
        if to.is_empty() || self.m.pos.y < self.w.0.height().min_y() as f64 || !self.can_update_path() {
            return None;
        }
        let target = self.m.nav_mut().target;
        if let Some(p) = self.m.following()
            && target.is_some_and(|t| to.contains(&t))
        {
            return Some(p.clone());
        }
        let p = super::super::types::get(self.m.kind).and_then(|t| t.builder.class.brain);
        let length = (self.attribute_value(Attribute::FollowRange) as f32).max(p.map_or(16.0, |p| p.required_path_length));
        let tall = (self.m.height() + 1.0).floor() as i32;
        let s = Search { tall, from: self.m.cell(), to, reach, length, nodes: (length * 16.0) as u32, doors: p.is_some_and(|p| p.opens_doors) };
        let (nodes, i, reached) = self.mobs.finder.search(&self.w, &s);
        let n = self.m.nav_mut();
        (n.target, n.reach) = (Some(to[i]), reach);
        n.reset_timeout();
        Some(NavPath::new(nodes, to[i], reached))
    }

    /// `GroundPathNavigation.findSurfacePosition`
    fn surface(&self, p: IVec3) -> IVec3 {
        let h = self.w.0.height();
        let air = |p: IVec3| self.block(p) == world::AIR;
        let solid = |p: IVec3| reg().state(self.block(p)).flag(flag::BLOCKS_MOTION);
        let (lo, hi) = (h.min_y(), h.max_y());
        let mut p = p;
        if air(p) {
            let mut q = p - IVec3::Y;
            while q.y >= lo && air(q) {
                q.y -= 1;
            }
            if q.y >= lo {
                return q + IVec3::Y;
            }
            q.y = p.y + 1;
            while q.y <= hi && air(q) {
                q.y += 1;
            }
            p = q;
        }
        if solid(p) {
            p.y += 1;
            while p.y <= hi && solid(p) {
                p.y += 1;
            }
        }
        p
    }

    /// `PathNavigation.moveTo(Path, speedModifier)`
    pub fn move_along(&mut self, p: &NavPath, speed: f32) {
        // 同一条路接着走，不从头来
        if self.m.following().is_none_or(|q| q.nodes != p.nodes) {
            self.follow(p);
        }
        if self.m.goal.is_none() {
            return;
        }
        self.m.pace = speed;
        let pos = self.nav_pos();
        let n = self.m.nav_mut();
        n.last_check = (n.tick, pos);
    }

    /// `PathNavigation.getPath`，走完了、停下了是 None。
    pub fn nav_path(&self) -> Option<&NavPath> {
        self.m.following()
    }

    /// `PathNavigation.isStuck`：上一条路是走不动才停的。
    pub fn is_stuck(&self) -> bool {
        self.m.ext.as_ref().and_then(|e| e.nav.as_ref()).is_some_and(|n| n.stuck)
    }

    /// `DefaultRandomPos.getPosTowards`，左右各 90 度。
    pub fn random_pos_towards(&mut self, horizontal: i32, vertical: i32, to: DVec3) -> Option<DVec3> {
        let away = self.m.pos * 2.0 - to;
        self.random_pos(horizontal, vertical, Some(away))
    }

    // ---------------- 看着、走向的东西 ----------------

    /// `PositionTracker.currentPosition`；那只生物不在世界里了是 None，正在死的还算在。
    pub fn tracker_position(&self, t: &PositionTracker) -> Option<DVec3> {
        match *t {
            PositionTracker::Block(_, p) => Some(p),
            PositionTracker::Entity { entity, track_eye_height, .. } => self.present(entity).map(|v| if track_eye_height { v.eye } else { v.pos }),
        }
    }

    /// `PositionTracker.currentBlockPosition`
    pub fn tracker_block(&self, t: &PositionTracker) -> Option<IVec3> {
        match *t {
            PositionTracker::Block(p, _) => Some(p),
            PositionTracker::Entity { entity, target_eye_height, .. } => {
                self.present(entity).map(|v| if target_eye_height { v.eye } else { v.pos }.floor().as_ivec3())
            }
        }
    }

    /// `PositionTracker.isVisibleBy`：生物要活着、在看得见的那份记忆里。
    pub fn tracker_visible(&self, t: &PositionTracker) -> bool {
        match *t {
            PositionTracker::Block(..) => true,
            PositionTracker::Entity { entity, .. } => self.entity(entity).is_some() && self.visible_entities().contains(self, entity),
        }
    }

    // ---------------- 附近的生物 ----------------

    /// 碰撞箱外扩 `grow` 以后碰得到的活着的生物和玩家，不算自己和旁观的，由近到远（一样远的按编号）。
    pub fn living_entities(&self, grow: DVec3) -> Vec<EntityRef> {
        let area = self.m.bbox().inflate(grow);
        let me = self.position();
        let mut l: Vec<(f64, u32, EntityRef)> = Vec::new();
        for p in self.mobs.players.iter().filter(|p| p.seen && area.intersects(&p.bbox)) {
            l.push((p.pos.distance_squared(me), p.who, EntityRef::Human(p.who)));
        }
        self.mobs.grid.near(me, grow.x.max(grow.z) + 2.0, |j| {
            let Some(o) = self.mobs.list.get(j).filter(|o| o.alive() && o.id != self.m.id && area.intersects(&o.bbox())) else { return };
            l.push((o.pos.distance_squared(me), o.id, EntityRef::Mob(o.id)));
        });
        l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        l.into_iter().map(|e| e.2).collect()
    }

    /// `range` 格以内的玩家，不算旁观的，由近到远。
    pub fn players_within(&self, range: f64) -> Vec<EntityRef> {
        let me = self.position();
        let mut l: Vec<(f64, u32)> = self.mobs.players.iter().filter(|p| p.seen).map(|p| (p.pos.distance_squared(me), p.who)).filter(|p| p.0 < range * range).collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        debug_assert!(l.iter().all(|p| is_player(p.1)));
        l.into_iter().map(|p| EntityRef::Human(p.1)).collect()
    }

    // ---------------- 门 ----------------

    /// 这一格是不是生物会开关的门（标签 `mob_interactable_doors`）；是的话开着没有。
    pub fn mob_door(&self, p: IVec3) -> Option<bool> {
        path::mob_door(self.block(p))
    }

    /// `DoorBlock.isWoodenDoor`：能用手开的门。
    pub fn is_wooden_door(&self, p: IVec3) -> bool {
        let id = self.block(p);
        path::is_door(id) && crate::uses::opens_by_hand(id)
    }

    /// `DoorBlock.setOpen`：开、关一扇门，有声音，另一半跟着变。这一刻的生物都走完才真的动。
    pub fn set_door(&mut self, p: IVec3, open: bool) {
        if self.mob_door(p).is_some_and(|now| now != open) {
            self.mobs.out.edits.push(Box::new(move |e| e.set_door(p, open)));
        }
    }

    /// 自己记着的路正从哪一格走向哪一格。
    pub fn path_step(&self) -> Option<(IVec3, IVec3)> {
        step_of(self.m)
    }

    /// 别的生物记着的路正从哪一格走向哪一格。
    pub fn path_step_of(&self, e: EntityRef) -> Option<(IVec3, IVec3)> {
        let EntityRef::Mob(id) = e else { return None };
        step_of(self.mobs.get(id)?)
    }
}

/// 记忆里有路时，正走着的那条走到哪了（重新找过的，记忆下一刻才换）。
fn step_of(m: &Mob) -> Option<(IVec3, IVec3)> {
    m.brain()?.memory(&mem::PATH)?;
    m.following()?.step(m)
}
