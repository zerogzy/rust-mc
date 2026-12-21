//! 气球（BalloonBlock + BalloonBlockEntity + BlockItemBalloon）。
//!
//! 能接结构线（麻绳、钢缆）；两块颜色（染料点上去），锤子换花样；潜行右键收回（掉在玩家脚下）。
//! 摔上去不疼（vitals 里和黏液块一起）；亮度 13 在方块数据里。
//! tech.v[0] = style（0 / 1），v[1] = colour0 + 1、v[2] = colour1 + 1（0 = 没染，白色）。
//! 物品带的高度（BALLOON_OFFSET，0..4）存在 ItemData::BalloonOffset：潜行右键 +1，放的时候往上挪这么多格。

use glam::{DVec3, IVec3};

use super::ItemData;
use crate::item::Stack;
use crate::place::{Edits, Use};
use crate::uses::Hand;

/// 物品上的高度（没有 = 0）。
pub fn offset(s: &Stack) -> i32 {
    if s.tag == 0 || s.name() != "balloon" {
        return 0;
    }
    match super::item_data(s.tag) {
        Some(ItemData::BalloonOffset(n)) => *n as i32,
        _ => 0,
    }
}

/// BlockItemBalloon.increaseOffset：+1，到 5 回 0。
pub fn next_offset(s: Stack) -> Stack {
    let n = (offset(&s) + 1) % 5;
    Stack { tag: if n == 0 { 0 } else { super::data_tag(&ItemData::BalloonOffset(n as u8)) }, ..s }
}

/// getConnectionOffset：另一头在下面、且够陡（水平 / 竖直 < 2.5）就从正中间下面出线，不然从朝那边的侧面出。
pub fn conn_offset(here: IVec3, other: IVec3) -> DVec3 {
    let d = other - here;
    if d.y < 0 {
        let dist = ((d.x * d.x + d.z * d.z) as f64).sqrt();
        if dist / (d.y.abs() as f64) < 2.5 {
            return DVec3::new(0.5, 0.09375, 0.5);
        }
    }
    if d.z.abs() > d.x.abs() {
        DVec3::new(0.5, 0.09375, if d.z > 0 { 0.78125 } else { 0.21875 })
    } else {
        DVec3::new(if d.x > 0 { 0.78125 } else { 0.21875 }, 0.09375, 0.5)
    }
}

/// BalloonBlockEntity.interact 里点的是哪一块（0 / 1）。hit = 点中位置在方块里的坐标。
pub fn target(style: i32, face: usize, hit: DVec3) -> usize {
    let mid = |v: f64| (0.375..=0.625).contains(&v);
    let band = hit.y > 0.5625 && hit.y < 0.75;
    match face / 2 {
        // Y 轴：style 0 才分，x、z 都不在中间的四个角是 1
        1 if style == 0 => usize::from(!(mid(hit.x) || mid(hit.z))),
        1 => 0,
        // Z 面看 x，X 面看 z；style 1 看高度那一圈
        2 if style == 0 => usize::from(!mid(hit.x)),
        0 if style == 0 => usize::from(!mid(hit.z)),
        _ => usize::from(band),
    }
}

impl Edits<'_> {
    /// BalloonBlockEntity.interact。
    pub(crate) fn balloon_use(&mut self, u: &Use, h: &mut Hand) -> Option<bool> {
        let p = u.pos;
        if h.shift {
            // 收回：方块没了，一个气球掉在玩家那儿
            let id = self.get(p);
            self.set(p, world::AIR);
            if let Some(item) = world::blocks::reg().item_id(id) {
                self.lv.events.push(crate::level::Event::Throw { pos: h.eye - DVec3::Y * 1.62, vel: DVec3::ZERO, stack: Stack::new(item, 1) });
            }
            return Some(true);
        }
        let name = h.held.map_or("", |s| s.name());
        let dye = name.strip_suffix("_dye").and_then(|c| crate::uses::DYES.iter().position(|d| *d == c))?;
        let style = self.tech_ref(p).map_or(0, |t| t.v[0]);
        let k = 1 + target(style, u.face, u.point - p.as_dvec3());
        let t = self.tech(p);
        if t.v[k] == dye as i32 + 1 {
            return None;
        }
        t.v[k] = dye as i32 + 1;
        Some(true)
    }

    /// BalloonBlock.onProjectileHit：砰一声没了（不掉东西），冒个爆炸烟。
    pub(crate) fn balloon_pop(&mut self, p: IVec3) {
        let c = p.as_dvec3() + 0.5;
        self.lv.sound_at(c, "entity.firework_rocket.blast", 1.5, 0.7);
        self.set(p, world::AIR);
        self.lv.puff("blast", c, DVec3::ZERO, 1);
    }

    /// hammerUseSide：换花样。
    pub(crate) fn balloon_hammer(&mut self, p: IVec3) -> bool {
        let t = self.tech(p);
        t.v[0] = 1 - t.v[0];
        true
    }

    /// BlockItemBalloon.placeBlock：照常放，再往上挪 offset 格（那格要能放）。
    pub fn balloon_place(&mut self, item: world::BlockId, off: i32, u: Use, player: &crate::collide::Aabb) -> Option<(IVec3, world::BlockId)> {
        let (p, state) = self.plan(item, u, player)?;
        let q = p + IVec3::Y * off;
        if off != 0 && self.get(q) != world::AIR {
            return None;
        }
        Some(self.put_placed(q, state))
    }

    /// BlockItemBalloon.use：对着空中，放在眼前一格（再往上 offset 格），那格要是空的。
    pub fn balloon_air(&mut self, eye: DVec3, look: DVec3, off: i32) -> bool {
        let q = (eye + look).floor().as_ivec3() + IVec3::Y * off;
        if self.get(q) != world::AIR {
            return false;
        }
        let Some(b) = world::blocks::reg().default_of("balloon") else { return false };
        self.put_placed(q, b);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets() {
        assert_eq!(conn_offset(IVec3::ZERO, IVec3::new(1, -5, 0)), DVec3::new(0.5, 0.09375, 0.5));
        assert_eq!(conn_offset(IVec3::ZERO, IVec3::new(5, -1, 0)), DVec3::new(0.78125, 0.09375, 0.5));
        assert_eq!(conn_offset(IVec3::ZERO, IVec3::new(0, 3, -4)), DVec3::new(0.5, 0.09375, 0.21875));
        // 顶上点四个角 = 1，中间十字 = 0
        assert_eq!(target(0, 2, DVec3::new(0.1, 0.9, 0.1)), 1);
        assert_eq!(target(0, 2, DVec3::new(0.5, 0.9, 0.1)), 0);
        assert_eq!(target(1, 4, DVec3::new(0.1, 0.6, 1.0)), 1);
        assert_eq!(target(1, 4, DVec3::new(0.1, 0.3, 1.0)), 0);
    }
}

#[cfg(test)]
mod light_tests {
    #[test]
    fn glows() {
        let r = world::blocks::reg();
        assert_eq!(r.state(r.default_of("balloon").unwrap()).light, 13);
    }
}
