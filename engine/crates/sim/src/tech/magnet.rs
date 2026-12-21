//! 电磁铁（ElectromagnetBlockEntity）。
//!
//! 没被红石控住（isRSPowered == 反过来）、扣得到 32 FE：前面 6 格那一片的掉落物往磁铁前面那格拉。
//! 掉落物在客户端：这里每刻把“谁在吸、往哪吸、吸哪一片”放进 Level.magnets，客户端照 performMagnetAttraction 改速度。
//! Tech：energy = 存的电（32000），v[0] = 红石反过来（螺丝刀潜行切）。

use glam::{DVec3, IVec3};
use world::BlockId;

use crate::collide::Aabb;
use crate::place::{Edits, ccw, cw, facing_of, vec};

pub const CAPACITY: i64 = 32000;
pub const CONSUMPTION: i64 = 32;
pub const RADIUS: i32 = 6;
/// performMagnetAttraction 的 minimumDistance。
pub const MIN_DIST: f64 = 0.75;
/// 刚被吸到跟前的，40 刻里别再吸（magnet_last_pulled）。
pub const COOLDOWN: u32 = 40;

#[derive(Clone, Copy, Debug)]
pub struct Magnet {
    /// 是哪个磁铁吸的（magnet_source = 方块坐标）。
    pub key: IVec3,
    pub source: DVec3,
    pub area: Aabb,
}

/// 吸的范围、往哪吸。
pub fn magnet_of(p: IVec3, id: BlockId) -> Magnet {
    let f = facing_of(id);
    let source = (p + vec(f)).as_dvec3() + DVec3::new(0.5, 0.75, 0.5);
    let (a, b) = if f / 2 != 1 {
        (p + vec(ccw(f)) * RADIUS - IVec3::Y * RADIUS, p + vec(f) * RADIUS + vec(cw(f)) * RADIUS + IVec3::Y * RADIUS)
    } else {
        (p + IVec3::new(-RADIUS, 0, -RADIUS), p + IVec3::new(RADIUS, 0, RADIUS) + vec(f) * RADIUS)
    };
    let (a, b) = (a.as_dvec3() + 0.5, b.as_dvec3() + 0.5);
    Magnet { key: p, source, area: Aabb::new(a.min(b), a.max(b)) }
}

/// performMagnetAttraction 对一个掉落物：返回 Some(新速度)（离得够远才拉）。
pub fn pull(m: &Magnet, pos: DVec3) -> Option<DVec3> {
    let d = m.source - pos;
    (d.length() > MIN_DIST).then(|| DVec3::new(d.x.min(1.0), d.y.min(1.0), d.z.min(1.0)) * 0.2)
}

impl Edits<'_> {
    /// tickServer。
    pub(crate) fn magnet_tick(&mut self, p: IVec3, id: BlockId) {
        let inverted = self.tech_ref(p).is_some_and(|t| t.v[0] != 0);
        if self.powered(p) != inverted {
            return;
        }
        let t = self.tech(p);
        let got = t.energy.min(CONSUMPTION);
        t.energy -= got;
        if got >= CONSUMPTION {
            self.lv.magnets.push(magnet_of(p, id));
        }
    }

    /// MutableEnergyStorage(32000)：除了正面都能进。
    pub(crate) fn magnet_receive(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let t = self.tech(p);
        let got = (CAPACITY - t.energy).min(amount as i64).max(0);
        if !simulate {
            t.energy += got;
        }
        got as i32
    }

    /// screwdriverUseSide：潜行才切红石反过来（不潜行也算用过）。
    pub(crate) fn magnet_screwdriver(&mut self, p: IVec3, shift: bool, say: &mut Option<(&'static str, Vec<crate::uses::Arg>)>) -> bool {
        if shift {
            let t = self.tech(p);
            t.v[0] ^= 1;
            *say = Some((if t.v[0] != 0 { "chat.immersiveengineering.info.rsControl.invertedOn" } else { "chat.immersiveengineering.info.rsControl.invertedOff" }, Vec::new()));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::blocks::reg;

    #[test]
    fn area() {
        let id = reg().with(reg().default_of("electromagnet").unwrap(), "facing", "north");
        let m = magnet_of(IVec3::ZERO, id);
        // 朝北：西 6、下 6 到 北 6 东 6 上 6（格子中心）
        assert_eq!((m.area.min, m.area.max), (DVec3::new(-5.5, -5.5, -5.5), DVec3::new(6.5, 6.5, 0.5)));
        assert_eq!(m.source, DVec3::new(0.5, 0.75, -0.5));
        let up = magnet_of(IVec3::ZERO, reg().with(id, "facing", "up"));
        assert_eq!((up.area.min, up.area.max), (DVec3::new(-5.5, 0.5, -5.5), DVec3::new(6.5, 6.5, 6.5)));
    }
}
