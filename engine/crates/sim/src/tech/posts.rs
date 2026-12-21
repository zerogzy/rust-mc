//! 杆子（PostBlock：木杆 / 钢杆 / 铝杆）：四格高（post_slave 0..3），顶上那格能用锤子往旁边伸横臂（horizontal_offset）。
//!
//! 原版的连接（hasConnection）是渲染、取形状时现算的；这里算好存在方块属性 north/south/west/east（none / up / down）里，
//! 邻居一变（updateShape）就重算，模型和碰撞箱都按属性走：
//! - 第 1、2 格：那面挨着一个居中的细东西（形状贴着这面、另一轴没到边）→ up；
//! - 第 3 格（中间）：那面有自己的横臂 → 横臂往下接（down）还是往上翘（up）；
//! - 横臂格：自己那个方向 = 下面有没有东西接着（down / up）。

use crate::place::{DOWN, E, Edits, HORIZONTAL, N, S, Use, W, num, vec, with, withb};
use glam::IVec3;
use world::blocks::{DIR_NAMES, flag, reg};
use world::{AIR, BlockId, WORLD_HEIGHT};

pub fn is_post(id: BlockId) -> bool {
    crate::level::kind(id) == crate::level::Kind::IePost
}

fn offset_dir(id: BlockId) -> Option<usize> {
    match reg().get(id, "horizontal_offset") {
        Some("north") => Some(N),
        Some("south") => Some(S),
        Some("west") => Some(W),
        Some("east") => Some(E),
        _ => None,
    }
}

fn slave(id: BlockId) -> u32 {
    num(id, "post_slave")
}

impl Edits<'_> {
    /// PostBlock.canIEBlockBePlaced：上面三格都能放。
    pub(crate) fn post_room(&self, p: IVec3) -> bool {
        (1..=3).all(|h| {
            let q = p + IVec3::Y * h;
            q.y < WORLD_HEIGHT && {
                let s = self.get(q);
                s == AIR || reg().state(s).flag(flag::REPLACEABLE)
            }
        })
    }

    /// onIEBlockPlacedBy：上面三格放占位。
    pub fn post_placed(&mut self, p: IVec3, state: BlockId) {
        for h in 1..=3 {
            let q = p + IVec3::Y * h;
            let wet = reg().state(self.get(q)).water();
            self.set(q, withb(with(state, "post_slave", &h.to_string()), "waterlogged", wet));
        }
        for h in 0..=3 {
            self.post_refresh(p + IVec3::Y * h);
        }
    }

    /// 按周围重算这格的连接属性。
    pub fn post_refresh(&mut self, p: IVec3) {
        let id = self.get(p);
        if !is_post(id) {
            return;
        }
        let s = self.post_state(p, id);
        if s != id {
            self.set(p, s);
        }
    }

    pub(crate) fn post_state(&self, p: IVec3, id: BlockId) -> BlockId {
        let mut s = id;
        for d in HORIZONTAL {
            s = with(s, DIR_NAMES[d], self.post_link(p, id, d));
        }
        s
    }

    /// PostBlock.hasConnectionInner（横臂格往下的那条另算：post_down）。
    fn post_link(&self, p: IVec3, id: BlockId, d: usize) -> &'static str {
        let r = reg();
        let h = slave(id);
        let q = p + vec(d);
        let n = self.get(q);
        match (h, offset_dir(id)) {
            (1 | 2, None) => {
                let Some(b) = bounds(r.outline(n)) else { return "none" };
                const EPS: f32 = 1.0e-7;
                let dist = match d {
                    N => b[5] - 1.0,
                    S => b[2],
                    W => b[3] - 1.0,
                    _ => b[0],
                };
                let side = if d == N || d == S { b[0] > EPS && b[3] < 1.0 - EPS } else { b[2] > EPS && b[5] < 1.0 - EPS };
                if dist.abs() < EPS && side { "up" } else { "none" }
            }
            // hasArmFor：那面是自己的横臂
            (3, None) => {
                if r.same_block(n, id) && slave(n) == 3 && offset_dir(n) == Some(d) {
                    if self.post_down(q, n) { "down" } else { "up" }
                } else {
                    "none"
                }
            }
            (3, Some(o)) if o == d => {
                if self.post_down(p, id) { "down" } else { "up" }
            }
            _ => "none",
        }
    }

    /// 横臂格往下有没有接着东西：下面不是空气、不能直接替换、形状顶到上沿（shapeReachesBlockFace）。
    fn post_down(&self, p: IVec3, _id: BlockId) -> bool {
        let n = self.get(p + vec(DOWN));
        if n == AIR || reg().state(n).flag(flag::REPLACEABLE) {
            return false;
        }
        bounds(reg().outline(n)).is_some_and(|b| b[4] >= 1.0)
    }

    /// hasArmFor：中间那格在 d 这面有横臂。
    fn post_has_arm(&self, c: IVec3, d: usize, block: BlockId) -> bool {
        let id = self.get(c);
        let r = reg();
        if !(r.same_block(id, block) && slave(id) == 3 && offset_dir(id).is_none()) {
            return false;
        }
        let a = self.get(c + vec(d));
        r.same_block(a, block) && slave(a) == 3 && offset_dir(a) == Some(d)
    }

    /// PostBlock.hammerUseSide：顶格点侧面伸出横臂（两边垂直的方向已经有臂就不行）；点横臂把它拆掉。
    pub(crate) fn post_hammer(&mut self, u: &Use) -> bool {
        let p = u.pos;
        let id = self.get(p);
        if !is_post(id) || slave(id) != 3 {
            return false;
        }
        match offset_dir(id) {
            None if HORIZONTAL.contains(&u.face) => {
                let q = p + vec(u.face);
                let n = self.get(q);
                if !(n == AIR || reg().state(n).flag(flag::REPLACEABLE)) {
                    return true;
                }
                let (cw, ccw) = (crate::place::cw(u.face), crate::place::ccw(u.face));
                if self.post_has_arm(p, cw, id) || self.post_has_arm(p, ccw, id) {
                    return true;
                }
                let wet = reg().state(n).water();
                let arm = withb(with(id, "horizontal_offset", DIR_NAMES[u.face]), "waterlogged", wet);
                let arm = HORIZONTAL.iter().fold(arm, |s, &d| with(s, DIR_NAMES[d], "none"));
                self.set(q, arm);
                self.post_refresh(q);
                self.post_refresh(p);
                true
            }
            Some(_) => {
                let left = self.leftover(id);
                self.set(p, left);
                let c = p - vec(offset_dir(id).unwrap());
                self.post_refresh(c);
                true
            }
            None => false,
        }
    }

    /// PostBlock.onRemove：拆了占位连主格一起拆，拆了主格把横臂和四格都拆掉（removeBlock，不掉东西）。
    pub(crate) fn post_removed(&mut self, p: IVec3, was: BlockId) {
        if !is_post(was) {
            return;
        }
        let h = slave(was) as i32;
        let r = reg();
        let part = |s: &Self, q: IVec3, i: u32| {
            let n = s.get(q);
            r.same_block(n, was) && slave(n) == i && offset_dir(n).is_none()
        };
        let mut gone = Vec::new();
        if h > 0 && offset_dir(was).is_none() {
            let m = p - IVec3::Y * h;
            if part(self, m, 0) {
                gone.push(m);
            }
        } else if h == 0 {
            let top = p + IVec3::Y * 3;
            for d in HORIZONTAL {
                let a = self.get(top + vec(d));
                if r.same_block(a, was) && offset_dir(a) == Some(d) {
                    gone.push(top + vec(d));
                }
            }
            for i in 0..=3 {
                if part(self, p + IVec3::Y * i as i32, i) {
                    gone.push(p + IVec3::Y * i as i32);
                }
            }
        }
        for q in gone {
            let n = self.get(q);
            if r.same_block(n, was) {
                let left = self.leftover(n);
                self.set(q, left);
            }
        }
    }
}

/// VoxelShape.bounds()；空形状 None。
fn bounds(bs: &[world::blocks::Box6]) -> Option<[f32; 6]> {
    let mut it = bs.iter();
    let f = *it.next()?;
    Some(it.fold(f, |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2]), a[3].max(b[3]), a[4].max(b[4]), a[5].max(b[5])]))
}
