//! 活塞：推得动哪些（原版 PistonStructureResolver）、推两刻的过程（PistonMovingBlockEntity）。

use crate::behavior::{UPDATE_ALL, UPDATE_CLIENTS, UPDATE_KNOWN_SHAPE, UPDATE_MOVE_BY_PISTON};
use crate::collide::Aabb;
use crate::level::{Event, Kind, Moving, kind};
use crate::place::{DOWN, Edits, UP, base, face, facing_of, is, on, vec, with, withb};
use crate::updates::{BlockEvent, hash_order};
use glam::{DVec3, IVec3};
use world::blocks::{Push, opposite, reg};
use world::{AIR, BlockId};

const LIMIT: usize = 12;

fn name(id: BlockId) -> &'static str {
    reg().block(id).name
}

fn sticky(id: BlockId) -> bool {
    matches!(name(id), "slime_block" | "honey_block")
}

/// 黏液块和蜂蜜块互相不粘。
fn sticks(a: BlockId, b: BlockId) -> bool {
    match (name(a), name(b)) {
        ("honey_block", "slime_block") | ("slime_block", "honey_block") => false,
        _ => sticky(a) || sticky(b),
    }
}

/// PistonBaseBlock.isPushable。
fn pushable(e: &Edits, id: BlockId, p: IVec3, dir: usize, allow_pop: bool, from: usize) -> bool {
    let h = e.height;
    if !h.contains(p.y) || !e.lv.border.bounds().has_block(p) {
        return false;
    }
    if id == AIR {
        return true;
    }
    let b = reg().block(id);
    if ["obsidian", "crying_obsidian"].contains(&b.name) || dir == DOWN && p.y == h.min_y() || dir == UP && p.y == h.max_y() {
        return false;
    }
    if kind(id) == Kind::Piston {
        return !on(id, "extended");
    }
    if b.hardness < 0.0 || b.push == Push::Block {
        return false;
    }
    if b.push == Push::Pop {
        return allow_pop;
    }
    if b.push == Push::PushOnly {
        return dir == from;
    }
    !is(id, "BaseEntityBlock")
}

struct Plan {
    piston: IVec3,
    dir: usize,
    push: Vec<IVec3>,
    pop: Vec<IVec3>,
}

impl Plan {
    fn new(e: &Edits, piston: IVec3, facing: usize, extending: bool) -> Option<Self> {
        let (dir, start) = if extending { (facing, piston + vec(facing)) } else { (opposite(facing), piston + vec(facing) * 2) };
        let mut s = Self { piston, dir, push: Vec::new(), pop: Vec::new() };
        let id = e.get(start);
        if !pushable(e, id, start, dir, false, facing) {
            if extending && id != AIR && reg().block(id).push == Push::Pop {
                s.pop.push(start);
                return Some(s);
            }
            return None;
        }
        if !s.line(e, start, dir) {
            return None;
        }
        let mut i = 0;
        while i < s.push.len() {
            let p = s.push[i];
            if sticky(e.get(p)) && !s.branches(e, p) {
                return None;
            }
            i += 1;
        }
        Some(s)
    }

    fn line(&mut self, e: &Edits, start: IVec3, from: usize) -> bool {
        let id = e.get(start);
        let dir = self.dir;
        if id == AIR || !pushable(e, id, start, dir, false, from) || start == self.piston || self.push.contains(&start) {
            return true;
        }
        // 后面粘着的也一起走
        let mut n = 1;
        if n + self.push.len() > LIMIT {
            return false;
        }
        let mut cur = id;
        while sticky(cur) {
            let p = start + vec(opposite(dir)) * n as i32;
            let prev = cur;
            cur = e.get(p);
            if cur == AIR || !sticks(prev, cur) || !pushable(e, cur, p, dir, false, opposite(dir)) || p == self.piston {
                break;
            }
            n += 1;
            if n + self.push.len() > LIMIT {
                return false;
            }
        }
        for i in (0..n).rev() {
            self.push.push(start + vec(opposite(dir)) * i as i32);
        }
        let mut added = n;
        for i in 1.. {
            let p = start + vec(dir) * i;
            if let Some(c) = self.push.iter().position(|q| *q == p) {
                // 撞上已经在队里的：把新加的这段挪到它前面
                let tail = self.push.split_off(self.push.len() - added);
                let rest = self.push.split_off(c);
                self.push.extend(tail);
                self.push.extend(rest);
                for j in 0..=c + added {
                    if j < self.push.len() {
                        let q = self.push[j];
                        if sticky(e.get(q)) && !self.branches(e, q) {
                            return false;
                        }
                    }
                }
                return true;
            }
            let id = e.get(p);
            if id == AIR {
                return true;
            }
            if !pushable(e, id, p, dir, true, dir) || p == self.piston {
                return false;
            }
            if reg().block(id).push == Push::Pop {
                self.pop.push(p);
                return true;
            }
            if self.push.len() >= LIMIT {
                return false;
            }
            self.push.push(p);
            added += 1;
        }
        true
    }

    fn branches(&mut self, e: &Edits, p: IVec3) -> bool {
        let id = e.get(p);
        for d in 0..6 {
            if d / 2 != self.dir / 2 {
                let q = p + vec(d);
                if sticks(id, e.get(q)) && !self.line(e, q, d) {
                    return false;
                }
            }
        }
        true
    }
}

impl Edits<'_> {
    /// PistonBaseBlock.getNeighborSignal：除了推的那面，其他几面有电就伸出去；上面那格的四周和顶上有电也算（半连接）。
    fn piston_signal(&self, p: IVec3, f: usize) -> bool {
        let up = p + vec(UP);
        (0..6).any(|d| d != f && self.emitted(p + vec(d), d) > 0) || self.emitted(p, DOWN) > 0 || (0..6).any(|d| d != DOWN && self.emitted(up + vec(d), d) > 0)
    }

    /// PistonBaseBlock.checkIfExtend：只排方块事件，到这一刻的方块事件阶段再动。
    pub(crate) fn check_piston(&mut self, p: IVec3, id: BlockId) {
        let f = facing_of(id);
        let what = match (self.piston_signal(p, f), on(id, "extended")) {
            (true, false) if Plan::new(self, p, f, true).is_some() => 0,
            (false, true) => {
                // 前面那块还没推到位就要缩：不拉它回来（黏性活塞丢下方块）
                let early = self.lv.moving.get(&(p + vec(f) * 2)).is_some_and(|m| m.extending && m.dir == f && (m.old < 0.5 || m.ticked == self.lv.time || self.lv.handling));
                if early { 2 } else { 1 }
            }
            _ => return,
        };
        let ev = BlockEvent { pos: p, block: reg().state(id).block, what };
        if !self.lv.block_events.contains(&ev) {
            self.lv.block_events.push_back(ev);
        }
    }

    /// PistonBaseBlock.triggerEvent。`what`：0 伸出去，1 缩回来，2 缩回来但不拉方块。
    pub(crate) fn piston_event(&mut self, p: IVec3, id: BlockId, what: u8) {
        let f = facing_of(id);
        let powered = self.piston_signal(p, f);
        if powered && what != 0 {
            return self.set_quietly(p, withb(id, "extended", true));
        }
        if what == 0 {
            if powered && self.move_blocks(p, id, f, true) {
                self.set_with(p, withb(id, "extended", true), UPDATE_ALL | UPDATE_MOVE_BY_PISTON);
                let pitch = self.float() * 0.25 + 0.6;
                self.lv.sound(p, "block.piston.extend", 0.5, pitch);
            }
            return;
        }
        let front = p + vec(f);
        self.settle_now(front);
        let sticky_piston = name(id) == "sticky_piston";
        let slot = with(face(base("moving_piston"), f), "type", if sticky_piston { "sticky" } else { "normal" });
        // 底座先变成“移动中”，两刻后恢复
        self.put(p, slot);
        self.start_moving(p, withb(id, "extended", false), opposite(f), false, true);
        self.lv.updates.around(p);
        self.shapes(p, None);
        self.flush();
        let mut pulled = false;
        if sticky_piston {
            let q = p + vec(f) * 2;
            if self.lv.moving.get(&q).is_some_and(|m| m.extending && m.dir == f) && kind(self.get(q)) == Kind::Moving {
                self.settle_now(q);
                pulled = true;
            } else {
                let n = self.get(q);
                let ok = what == 1 && n != AIR && pushable(self, n, q, opposite(f), false, f) && (reg().block(n).push == Push::Normal || kind(n) == Kind::Piston);
                if ok {
                    self.move_blocks(p, id, f, false);
                    pulled = true;
                }
            }
        }
        if !pulled {
            self.set(front, AIR);
        }
        let pitch = self.float() * 0.15 + 0.6;
        self.lv.sound(p, "block.piston.contract", 0.5, pitch);
    }

    fn start_moving(&mut self, p: IVec3, id: BlockId, dir: usize, extending: bool, source: bool) {
        self.lv.seq += 1;
        self.lv.moving.insert(p, Moving { id, dir, extending, source, progress: 0.0, old: 0.0, born: self.lv.seq, ticked: 0 });
    }

    /// PistonBaseBlock.moveBlocks。摆放时只发形状更新，全部摆好以后才通知邻居（原来的位置，从最远的开始）。
    fn move_blocks(&mut self, p: IVec3, id: BlockId, f: usize, extending: bool) -> bool {
        let head = p + vec(f);
        if !extending && kind(self.get(head)) == Kind::PistonHead {
            self.put(head, AIR);
        }
        let Some(plan) = Plan::new(self, p, f, extending) else { return false };
        let dir = plan.dir;
        let moving = face(base("moving_piston"), dir);
        let blocks: Vec<(IVec3, BlockId)> = plan.push.iter().map(|&q| (q, self.get(q))).collect();
        for &q in plan.pop.iter().rev() {
            let n = self.get(q);
            self.destroy(q, n, None, true);
        }
        let mut gone: Vec<IVec3> = plan.push.clone();
        for &(q, b) in blocks.iter().rev() {
            let to = q + vec(dir);
            gone.retain(|g| *g != to);
            self.put(to, moving);
            self.start_moving(to, withb(b, "waterlogged", false), dir, extending, false);
            self.shapes(to, None);
        }
        if extending {
            let sticky_piston = name(id) == "sticky_piston";
            let h = with(with(face(base("piston_head"), f), "type", if sticky_piston { "sticky" } else { "normal" }), "short", "false");
            gone.retain(|g| *g != head);
            self.put(head, moving);
            self.start_moving(head, h, dir, true, true);
            self.shapes(head, None);
        }
        hash_order(&mut gone);
        for &g in &gone {
            self.set_with(g, AIR, UPDATE_CLIENTS | UPDATE_KNOWN_SHAPE | UPDATE_MOVE_BY_PISTON);
        }
        for &g in &gone {
            self.shapes(g, None);
        }
        for &(q, _) in blocks.iter().rev() {
            self.lv.updates.around(q);
        }
        if extending {
            self.lv.updates.around(head);
        }
        self.flush();
        true
    }

    /// 停在目的地：按新邻居算形状，站不住就碎。
    fn settle(&mut self, p: IVec3, id: BlockId) {
        let mut new = id;
        for d in crate::place::UPDATE_ORDER {
            if new != AIR {
                let n = self.get(p + vec(d));
                new = self.update_shape(new, p, d, n);
            }
        }
        if new == AIR {
            self.set_with(p, id, UPDATE_KNOWN_SHAPE | UPDATE_MOVE_BY_PISTON);
            return self.destroy(p, id, None, true);
        }
        let new = withb(new, "waterlogged", false);
        self.set_with(p, new, UPDATE_ALL | UPDATE_MOVE_BY_PISTON);
        // 侦测器被推到位也算看见了变化（`updateFromNeighbourShapes` 里调了它的 `updateShape`）
        let now = self.get(p);
        if kind(now) == Kind::Observer {
            self.observe(p, now, facing_of(now));
        }
        self.lv.updates.one(p);
    }

    /// PistonMovingBlockEntity.finalTick：不等走完，现在就停下；是活塞头就没了。
    fn settle_now(&mut self, p: IVec3) {
        let Some(m) = self.lv.moving.get(&p).copied().filter(|m| m.old < 1.0) else { return };
        self.lv.moving.remove(&p);
        if kind(self.get(p)) == Kind::Moving {
            if m.source {
                self.set(p, AIR);
                self.lv.updates.one(p);
            } else {
                self.settle(p, m.id);
            }
        }
        self.flush();
    }

    /// 每刻走半格，第三刻落定。先动的先算，一格一格来：前一格落定、通知完，再轮到后一格。
    pub(crate) fn move_pistons(&mut self) {
        if self.lv.moving.is_empty() {
            return;
        }
        let mut list: Vec<(IVec3, u64)> = self.lv.moving.iter().map(|(p, m)| (*p, m.born)).collect();
        let mut pushed = std::collections::HashMap::new();
        list.sort_by_key(|(p, born)| (*born, p.y, p.x, p.z));
        let border = self.lv.border.bounds();
        for (p, born) in list {
            if !self.height.contains(p.y) {
                continue;
            }
            // 前面那些落定时可能让它提前停下，或者换成了新的一块；推到世界边界外面的停在半路，和别的方块实体一样不走刻（`LevelChunk.isTicking`）
            let Some(mut m) = self.lv.moving.get(&p).copied().filter(|m| m.born == born && self.loaded_at(p) && border.has_block(p)) else { continue };
            (m.ticked, m.old) = (self.lv.time, m.progress);
            if m.old >= 1.0 {
                self.lv.moving.remove(&p);
                if kind(self.get(p)) == Kind::Moving {
                    self.settle(p, m.id);
                }
                self.flush();
                continue;
            }
            m.progress = (m.progress + 0.5).min(1.0);
            self.shove(p, &m, &mut pushed);
            self.lv.moving.insert(p, m);
        }
    }

    /// 把站在路上的东西推走。
    fn shove(&mut self, p: IVec3, m: &Moving, pushed: &mut std::collections::HashMap<u32, DVec3>) {
        if self.lv.bodies.is_empty() && self.lv.loose.is_empty() && self.lv.orbs.is_empty() {
            return;
        }
        let shape = if m.source && !m.extending { return } else { reg().collision(m.id) };
        let v = vec(m.dir).as_dvec3();
        let (a, b) = (p.as_dvec3() + v * (m.old as f64 - 1.0), p.as_dvec3() + v * (m.progress as f64 - 1.0));
        let slime = name(m.id) == "slime_block";
        let honey = name(m.id) == "honey_block" && m.dir / 2 != 1;
        for q in shape {
            let (lo, hi) = (DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64), DVec3::new(q[3] as f64, q[4] as f64, q[5] as f64));
            let now = Aabb::new(b + lo, b + hi);
            let sweep = Aabb::new((a + lo).min(b + lo), (a + hi).max(b + hi));
            for i in 0..self.lv.bodies.len() {
                let bb = self.lv.bodies[i].bbox;
                let ride = honey && bb.min.y >= now.max.y - 0.07 && bb.min.y <= now.max.y + 0.1 && bb.intersects(&now.offset(DVec3::new(0.0, 0.1, 0.0)));
                let delta = if ride {
                    v * 0.5
                } else if bb.intersects(&sweep) {
                    let ax = m.dir / 2;
                    let d = if m.dir % 2 == 0 { now.max[ax] - bb.min[ax] } else { bb.max[ax] - now.min[ax] };
                    if d <= 0.0 {
                        continue;
                    }
                    v * (d.min(0.5) + 0.01)
                } else {
                    continue;
                };
                self.lv.bodies[i].bbox = bb.offset(delta);
                self.lv.events.push(Event::Push { body: i, delta, launch: slime.then_some(m.dir) });
            }
            let small = self.lv.loose.iter_mut().filter(|l| l.stack.is_some()).map(|l| (Aabb::at_feet(l.pos, 0.25, 0.25), &mut l.pos));
            for (bb, pos) in small {
                if bb.intersects(&sweep) {
                    let ax = m.dir / 2;
                    let d = if m.dir % 2 == 0 { now.max[ax] - bb.min[ax] } else { bb.max[ax] - now.min[ax] };
                    if d > 0.0 {
                        *pos += v * (d.min(0.5) + 0.01);
                    }
                }
            }
            for i in 0..self.lv.orbs.len() {
                let o = &self.lv.orbs[i];
                let bb = o.bbox();
                if !o.here() || !bb.intersects(&sweep) || !self.loaded_at(o.pos.floor().as_ivec3()) {
                    continue;
                }
                let ax = m.dir / 2;
                let d = if m.dir % 2 == 0 { now.max[ax] - bb.min[ax] } else { bb.max[ax] - now.min[ax] };
                if d <= 0.0 {
                    continue;
                }
                // Entity.limitPistonMovement：同一刻同一轴累计最多推 0.51 格，再按周围的碰撞盒截断。
                let total = pushed.entry(o.key).or_default();
                let limited = (total[ax] + v[ax] * (d.min(0.5) + 0.01)).clamp(-0.51, 0.51);
                let step = limited - total[ax];
                total[ax] = limited;
                if step.abs() <= 1e-5 {
                    continue;
                }
                let mut delta = DVec3::ZERO;
                delta[ax] = step;
                let reach = bb.expand_towards(delta);
                let mut boxes = Vec::new();
                crate::collide::collect(self, &reach, Default::default(), &mut boxes);
                self.lv.border.bounds().walls(o.pos, &reach, &mut boxes);
                let moved = crate::collide::collide_with_shapes(delta, &bb, &boxes);
                let o = &mut self.lv.orbs[i];
                o.pos += moved;
                if slime {
                    o.delta[ax] = v[ax];
                }
                o.kicks = o.kicks.wrapping_add(1);
            }
        }
    }
}

/// 移动中的方块现在的碰撞箱。
pub fn moving_boxes(p: IVec3, m: &Moving) -> impl Iterator<Item = Aabb> + '_ {
    let o = p.as_dvec3() + m.offset(1.0);
    let still = m.source && !m.extending;
    reg().collision(if still { AIR } else { m.id }).iter().map(move |q| Aabb::new(o + DVec3::new(q[0] as f64, q[1] as f64, q[2] as f64), o + DVec3::new(q[3] as f64, q[4] as f64, q[5] as f64)))
}
