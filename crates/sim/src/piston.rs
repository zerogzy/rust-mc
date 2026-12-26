//! 活塞：推得动哪些（原版 PistonStructureResolver）、推两刻的过程（PistonMovingBlockEntity）。

use crate::collide::Aabb;
use crate::level::{Event, Kind, Moving, kind};
use crate::place::{DOWN, Edits, UP, base, face, facing_of, is, on, vec, with, withb};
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
    /// 除了推的那面，其他五面有电就伸出去。
    fn piston_signal(&self, p: IVec3, f: usize) -> bool {
        (0..6).any(|d| d != f && self.emitted(p + vec(d), d) > 0)
    }

    pub(crate) fn check_piston(&mut self, p: IVec3, id: BlockId) {
        let f = facing_of(id);
        let want = self.piston_signal(p, f);
        let out = on(id, "extended");
        if want == out {
            return;
        }
        let front = p + vec(f);
        // 还在动：等它停下来（停下时会再通知一次）。卡在世界边界外面的不会自己停，不等
        let far = front + vec(f);
        let border = self.lv.border.bounds();
        if [front, far].iter().any(|q| self.lv.moving.contains_key(q) && border.has_block(*q)) {
            return;
        }
        if want {
            if self.move_blocks(p, id, f, true) {
                self.set(p, withb(id, "extended", true));
                let pitch = self.float() * 0.25 + 0.6;
                self.lv.sound(p, "block.piston.extend", 0.5, pitch);
            }
            return;
        }
        let sticky_piston = name(id) == "sticky_piston";
        let moving = base("moving_piston");
        let slot = with(face(moving, f), "type", if sticky_piston { "sticky" } else { "normal" });
        // 底座先变成“移动中”，两刻后恢复
        self.put(p, slot);
        self.lv.moving.insert(p, Moving { id: withb(id, "extended", false), dir: opposite(f), extending: false, source: true, progress: 0.0, old: 0.0 });
        self.lv.moving.remove(&front);
        // 粘性活塞把卡在边界外的那块当场落定，不拉回来（`triggerEvent` 里的 `finalTick`）
        let stuck = self.lv.moving.get(&far).copied().filter(|m| sticky_piston && m.dir == f && m.extending && !m.source);
        if let Some(m) = stuck {
            self.lv.moving.remove(&far);
            self.set(far, m.id);
        }
        let pulled = sticky_piston && stuck.is_none() && {
            let q = far;
            let n = self.get(q);
            let ok = n != AIR && pushable(self, n, q, opposite(f), false, f) && (reg().block(n).push == Push::Normal || kind(n) == Kind::Piston);
            ok && self.move_blocks(p, id, f, false)
        };
        if !pulled {
            self.set(front, AIR);
        }
        for d in 0..6 {
            self.lv.mark(p + vec(d));
        }
        let pitch = self.float() * 0.15 + 0.6;
        self.lv.sound(p, "block.piston.contract", 0.5, pitch);
    }

    /// PistonBaseBlock.moveBlocks。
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
            self.lv.moving.insert(to, Moving { id: withb(b, "waterlogged", false), dir, extending, source: false, progress: 0.0, old: 0.0 });
        }
        if extending {
            let sticky_piston = name(id) == "sticky_piston";
            let h = with(with(face(base("piston_head"), f), "type", if sticky_piston { "sticky" } else { "normal" }), "short", "false");
            gone.retain(|g| *g != head);
            self.put(head, moving);
            self.lv.moving.insert(head, Moving { id: h, dir, extending: true, source: true, progress: 0.0, old: 0.0 });
        }
        for g in gone {
            // 先当成原来的方块被拿走，邻居才会跟着变
            self.set(g, AIR);
        }
        for (q, b) in blocks {
            self.lv.mark(q);
            for d in 0..6 {
                let n = q + vec(d);
                self.lv.mark(n);
                let o = self.get(n);
                self.observe(n, o, opposite(d));
            }
            if reg().state(b).flag(world::blocks::flag::ANALOG) {
                self.analog_changed(q);
            }
        }
        true
    }

    /// 每刻走半格，第三刻落定。
    pub(crate) fn move_pistons(&mut self) {
        if self.lv.moving.is_empty() {
            return;
        }
        let mut list: Vec<(IVec3, Moving)> = self.lv.moving.iter().map(|(p, m)| (*p, *m)).collect();
        list.sort_by_key(|(p, _)| (p.y, p.x, p.z));
        let mut done = Vec::new();
        let border = self.lv.border.bounds();
        for (p, mut m) in list {
            // 推到世界边界外面的停在半路，和别的方块实体一样不走刻（`LevelChunk.isTicking`）
            if !self.loaded_at(p) || !border.has_block(p) {
                continue;
            }
            m.old = m.progress;
            if m.old >= 1.0 {
                self.lv.moving.remove(&p);
                done.push((p, m));
                continue;
            }
            m.progress = (m.progress + 0.5).min(1.0);
            self.shove(p, &m);
            self.lv.moving.insert(p, m);
        }
        let mut place = Vec::new();
        for (p, m) in done {
            if kind(self.get(p)) != Kind::Moving {
                continue;
            }
            if m.source && m.extending || !m.source || kind(m.id) == Kind::Piston {
                place.push((p, m.id));
            } else {
                place.push((p, AIR));
            }
        }
        // 先全部落位再通知，免得一半没到位就有人反应
        for &(p, id) in &place {
            self.put(p, id);
        }
        for (p, id) in place {
            if id != AIR && !self.survives(id, p) {
                self.destroy(p, id, None, true);
                continue;
            }
            self.put(p, AIR);
            self.set(p, id);
            if id == AIR {
                for d in 0..6 {
                    self.lv.mark(p + vec(d));
                }
            }
            // 形状要按新邻居算（栅栏、楼梯……）
            for d in 0..6 {
                let now = self.get(p);
                let n = self.get(p + vec(d));
                let new = self.update_shape(now, p, d, n);
                if new != now {
                    self.set(p, new);
                }
            }
        }
        self.flush();
    }

    /// 把站在路上的东西推走。
    fn shove(&mut self, p: IVec3, m: &Moving) {
        if self.lv.bodies.is_empty() && self.lv.loose.is_empty() {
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
            for l in &mut self.lv.loose {
                let bb = Aabb::at_feet(l.pos, 0.25, 0.25);
                if l.stack.is_some() && bb.intersects(&sweep) {
                    let ax = m.dir / 2;
                    let d = if m.dir % 2 == 0 { now.max[ax] - bb.min[ax] } else { bb.max[ax] - now.min[ax] };
                    if d > 0.0 {
                        l.pos += v * (d.min(0.5) + 0.01);
                    }
                }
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
