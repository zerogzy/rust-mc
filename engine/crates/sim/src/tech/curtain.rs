//! 条帘（StripCurtainBlock + StripCurtainBlockEntity + RGBColourationRecipe）。
//!
//! 方块实体存在 Tech.v：v[0] = 红石信号（0 / 15），v[1] = 强信号（螺丝刀切），v[2] = 颜色 ^ 0xFFFFFF（0 = 白）。
//! 挂墙上（ceiling_attached=false）：每 4 刻看一次横杆下面那块有没有东西，有就 15、没有就 0。
//! 挂天花板：东西碰到就 15（onEntityCollision），每 4 刻看到没东西了归 0。

use glam::{DVec3, IVec3};
use world::BlockId;

use super::{ItemData, data_tag, item_data};
use crate::collide::Aabb;
use crate::item::Stack;
use crate::place::{Edits, N, S, facing_of, on, vec, withb};
use world::blocks::opposite;

/// StripCurtainBlockEntity.bounds。
pub const BOUNDS: [[f64; 6]; 6] = [
    [0.0, 0.0, 0.0, 1.0, 0.1875, 0.0625],
    [0.0, 0.0, 0.9375, 1.0, 0.1875, 1.0],
    [0.0, 0.0, 0.0, 0.0625, 0.1875, 1.0],
    [0.9375, 0.0, 0.0, 1.0, 0.1875, 1.0],
    [0.0, 0.8125, 0.46875, 1.0, 1.0, 0.53125],
    [0.46875, 0.8125, 0.0, 0.53125, 1.0, 1.0],
];

/// 用哪个框：天花板按轴 4 / 5，墙上按 (facing.ordinal - 2) % 4（北 0 南 1 西 2 东 3）。
pub fn bound_index(id: BlockId) -> usize {
    let f = facing_of(id);
    if on(id, "ceiling_attached") {
        return if matches!(f, N | S) { 4 } else { 5 };
    }
    match f {
        N => 0,
        S => 1,
        1 => 2,
        _ => 3,
    }
}

/// 物品 / 方块的颜色（0xRRGGBB，默认白）。
pub fn colour_of(tag: u32) -> u32 {
    match item_data(tag) {
        Some(ItemData::Colour(c)) => *c,
        _ => 0xFFFFFF,
    }
}

pub fn colour_tag(c: u32) -> u32 {
    if c & 0xFFFFFF == 0xFFFFFF { 0 } else { data_tag(&ItemData::Colour(c & 0xFFFFFF)) }
}

/// RGBColourationRecipe.assemble：条帘（原来的颜色算一份）+ 染料，按最亮的那一分量平均。
pub fn recolour(target: u32, dyes: &[u32]) -> u32 {
    let mut sum = [0i32; 3];
    let mut j = 0i32;
    let mut n = 0i32;
    let (r, g, b) = (((target >> 16) & 0xFF) as f32 / 255.0, ((target >> 8) & 0xFF) as f32 / 255.0, (target & 0xFF) as f32 / 255.0);
    j += (r.max(g.max(b)) * 255.0) as i32;
    sum[0] += (r * 255.0) as i32;
    sum[1] += (g * 255.0) as i32;
    sum[2] += (b * 255.0) as i32;
    n += 1;
    for &c in dyes {
        let (r, g, b) = (((c >> 16) & 0xFF) as i32, ((c >> 8) & 0xFF) as i32, (c & 0xFF) as i32);
        j += r.max(g.max(b));
        sum[0] += r;
        sum[1] += g;
        sum[2] += b;
        n += 1;
    }
    let [r, g, b] = sum.map(|v| v / n);
    let m = j as f32 / n as f32;
    let hi = r.max(g.max(b)) as f32;
    let [r, g, b] = [r, g, b].map(|v| (v as f32 * m / hi) as i32);
    (((r << 8) + g) << 8).wrapping_add(b) as u32 & 0xFFFFFF
}

/// 合成格里的条帘染色（matches：一个条帘，其余全是染料，至少一个染料）。
pub fn craft(items: &[Stack]) -> Option<Stack> {
    let mut target = None;
    let mut dyes = Vec::new();
    for s in items {
        if target.is_none() && s.name() == "strip_curtain" {
            target = Some(*s);
        } else {
            dyes.push(crate::backpack::dye_color(s.name())?);
        }
    }
    let t = target?;
    if dyes.is_empty() {
        return None;
    }
    let c = recolour(colour_of(t.tag), &dyes);
    Some(Stack { count: 1, tag: colour_tag(c), ..t })
}

impl Edits<'_> {
    fn curtain_box(&self, p: IVec3, id: BlockId) -> Aabb {
        let b = BOUNDS[bound_index(id)];
        let o = p.as_dvec3();
        Aabb::new(o + DVec3::new(b[0], b[1] - 0.8125, b[2]), o + DVec3::new(b[3], b[4], b[5]))
    }

    fn curtain_any(&self, bb: &Aabb) -> bool {
        self.lv.bodies.iter().any(|b| b.bbox.intersects(bb)) || self.lv.loose.iter().any(|l| l.stack.is_some() && Aabb::at_feet(l.pos, 0.25, 0.25).intersects(bb))
    }

    /// getStrongSignalSide：天花板 = 上，墙上 = 朝向。
    fn curtain_strong_side(id: BlockId) -> usize {
        if on(id, "ceiling_attached") { 2 } else { facing_of(id) }
    }

    /// sendRSUpdates：自己和强信号那边那格的邻居都通知。
    fn curtain_notify(&mut self, p: IVec3, id: BlockId) {
        let a = p + vec(Self::curtain_strong_side(id));
        for d in 0..6 {
            self.lv.mark(p + vec(d));
            self.lv.mark(a + vec(d));
        }
    }

    fn curtain_set(&mut self, p: IVec3, id: BlockId, v: i32) {
        self.tech(p).v[0] = v;
        self.curtain_notify(p, id);
    }

    /// tickServer + onEntityCollision（碰撞每刻都有，所以天花板的每刻看）。
    pub(crate) fn curtain_tick(&mut self, p: IVec3, id: BlockId) {
        let ceil = on(id, "ceiling_attached");
        let sig = self.tech_ref(p).map_or(0, |t| t.v[0]);
        let bb = self.curtain_box(p, id);
        if ceil && sig == 0 && self.curtain_any(&bb) {
            return self.curtain_set(p, id, 15);
        }
        if self.lv.time % 4 != ((p.x ^ p.z) & 3) as u64 {
            return;
        }
        let any = self.curtain_any(&bb);
        if !ceil && any && sig == 0 {
            self.curtain_set(p, id, 15);
        } else if !any && sig != 0 {
            self.curtain_set(p, id, 0);
        }
    }

    /// getWeakRSOutput / getStrongRSOutput（d = 问的那格 → 条帘的方向）。
    pub(crate) fn curtain_signal(&self, p: IVec3, id: BlockId, d: usize, strong: bool) -> u8 {
        let Some(t) = self.tech_ref(p) else { return 0 };
        let weak = if d == 3 { 0 } else { t.v[0].clamp(0, 15) as u8 };
        if !strong {
            return weak;
        }
        if t.v[1] != 0 && d == opposite(Self::curtain_strong_side(id)) { weak } else { 0 }
    }

    /// screwdriverUseSide：强信号开关。
    pub(crate) fn curtain_screwdriver(&mut self, p: IVec3, id: BlockId, say: &mut Option<(&'static str, Vec<crate::uses::Arg>)>) -> bool {
        let t = self.tech(p);
        t.v[1] ^= 1;
        *say = Some((if t.v[1] != 0 { "chat.immersiveengineering.info.rsControl.strongSignal.true" } else { "chat.immersiveengineering.info.rsControl.strongSignal.false" }, Vec::new()));
        self.curtain_notify(p, id);
        true
    }

    /// onDirectionalPlacement：点的是下面（天花板底面）就挂天花板。
    pub(crate) fn curtain_placed(&mut self, p: IVec3, state: BlockId) {
        let ceil = self.placer_use.is_some_and(|u| u.face == 3);
        if on(state, "ceiling_attached") != ceil {
            self.set(p, withb(state, "ceiling_attached", ceil));
        }
    }

    /// onBEPlaced：物品的颜色。
    pub(crate) fn curtain_unpack(&mut self, p: IVec3, item: Stack) {
        self.tech(p).v[2] = (colour_of(item.tag) ^ 0xFFFFFF) as i32;
    }

    /// getBlockEntityDrop：带着颜色。
    pub(crate) fn curtain_drop(&mut self, p: IVec3) -> Option<Vec<Stack>> {
        let c = self.tech_ref(p).map_or(0xFFFFFF, |t| t.v[2] as u32 ^ 0xFFFFFF);
        let s = Stack::named("strip_curtain", 1)?;
        Some(vec![Stack { tag: colour_tag(c), ..s }])
    }
}

/// 方块实体的颜色（画的时候用）。
pub fn colour(t: Option<&super::Tech>) -> u32 {
    t.map_or(0xFFFFFF, |t| (t.v[2] as u32 ^ 0xFFFFFF) & 0xFFFFFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recolour_matches_ie() {
        // 白条帘 + 红染料：((255+176)/2, (255+46)/2, (255+38)/2) = (215,150,146)，亮度 (255+176)/2=215.5
        let c = recolour(0xFFFFFF, &[0xB02E26]);
        assert_eq!(c, (215 << 16) | (150 << 8) | 146);
    }
}
