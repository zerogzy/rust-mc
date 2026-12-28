// 照抄原版 26.3 net/minecraft/world/level/border/{WorldBorder,BorderStatus}.java
// 改动：挡人的墙是四个无限大的盒子，不是 VoxelShape；四条边单独一份 `Bounds`，给拿不到 `Level` 的地方抄；
// 没有监听器（联机的包归联机的变更）。
//! 世界边界（openspec 变更 commands-world design.md D1、D2）。

use crate::Aabb;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};

/// 最大多宽（源码写的是 `5.999997E7F`，32 位浮点数里是 59999968）。
pub const MAX_SIZE: f64 = 5.999997E7_f32 as f64;
/// 中心最远在哪；四条边也不超过这么远。
pub const MAX_CENTER: f64 = 2.9999984E7;

/// 四条边在哪。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min_x: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_z: f64,
}

impl Default for Bounds {
    fn default() -> Self {
        Self::around(0.0, 0.0, MAX_SIZE)
    }
}

impl Bounds {
    fn around(x: f64, z: f64, size: f64) -> Self {
        let edge = |v: f64| v.clamp(-MAX_CENTER, MAX_CENTER);
        let half = size / 2.0;
        Self { min_x: edge(x - half), min_z: edge(z - half), max_x: edge(x + half), max_z: edge(z + half) }
    }

    /// `isWithinBounds(x, z, margin)`
    fn within(&self, x: f64, z: f64, margin: f64) -> bool {
        x >= self.min_x - margin && x < self.max_x + margin && z >= self.min_z - margin && z < self.max_z + margin
    }

    /// `isWithinBounds(x, z)`
    #[inline]
    pub fn has(&self, x: f64, z: f64) -> bool {
        self.within(x, z, 0.0)
    }

    /// `isWithinBounds(BlockPos)`
    #[inline]
    pub fn has_block(&self, p: IVec3) -> bool {
        self.has(p.x as f64, p.z as f64)
    }

    /// `isWithinBounds(ChunkPos)`：整个区块都在里面。
    #[inline]
    pub fn has_column(&self, cx: i32, cz: i32) -> bool {
        let (x, z) = (cx as f64 * 16.0, cz as f64 * 16.0);
        self.has(x, z) && self.has(x + 15.0, z + 15.0)
    }

    /// `isWithinBounds(AABB)`
    #[inline]
    pub fn has_box(&self, b: &Aabb) -> bool {
        const E: f64 = 1.0E-5_f32 as f64;
        self.has(b.min.x, b.min.z) && self.has(b.max.x - E, b.max.z - E)
    }

    /// `getDistanceToBorder`：到最近的边还有多远，在外面是负的。
    #[inline]
    pub fn distance(&self, x: f64, z: f64) -> f64 {
        (x - self.min_x).min(self.max_x - x).min(z - self.min_z).min(self.max_z - z)
    }

    /// `clampVec3ToBound`
    pub fn clamp(&self, p: DVec3) -> DVec3 {
        const E: f64 = 1.0E-5_f32 as f64;
        // 边界可以窄到两条边贴在一起（都夹在最远处），这时 `clamp` 会崩，照 `Mth.clamp` 先比下限
        let one = |v: f64, lo: f64, hi: f64| if v < lo { lo } else { v.min(hi) };
        DVec3::new(one(p.x, self.min_x, self.max_x - E), p.y, one(p.z, self.min_z, self.max_z - E))
    }

    /// 脚在 `pos`、身体是 `body` 的东西要不要被边界挡（`isInsideCloseToBorder`）；要就把墙放进 `out`（`getCollisionShape`：
    /// 取整后的方框外面全是墙）。
    #[inline]
    pub fn walls(&self, pos: DVec3, body: &Aabb, out: &mut Vec<Aabb>) {
        let wide = (body.max.x - body.min.x).abs().max((body.max.z - body.min.z).abs()).max(1.0);
        if self.distance(pos.x, pos.z) >= wide * 2.0 || !self.within(pos.x, pos.z, wide) {
            return;
        }
        let (lo, hi) = (DVec3::splat(f64::NEG_INFINITY), DVec3::splat(f64::INFINITY));
        out.push(Aabb { min: lo, max: hi.with_x(self.min_x.floor()) });
        out.push(Aabb { min: lo.with_x(self.max_x.ceil()), max: hi });
        out.push(Aabb { min: lo, max: hi.with_z(self.min_z.floor()) });
        out.push(Aabb { min: lo.with_z(self.max_z.ceil()), max: hi });
    }

    /// 从里面的 `from` 飞到 `to`，飞出去了就给在边上的那一点（`CollisionGetter.clipIncludingBorder`）。
    /// `to` 是撞上方块的地方，没撞上是这一步的终点：先撞上外面的方块也算撞在边界上。
    pub fn clip(&self, from: DVec3, to: DVec3) -> Option<DVec3> {
        (self.has(from.x, from.z) && !self.has(to.x, to.z)).then(|| self.clamp(to))
    }
}

/// 边界在变大、变小还是没变（`BorderStatus`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Growing,
    Shrinking,
    Stationary,
}

impl Status {
    /// `BorderStatus.getColor`
    pub fn color(self) -> u32 {
        match self {
            Status::Growing => 0x40FF80,
            Status::Shrinking => 0xFF3030,
            Status::Stationary => 0x20A0FF,
        }
    }
}

/// 正在变（`MovingBorderExtent`）。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moving {
    from: f64,
    to: f64,
    /// 一共几刻。
    ticks: i64,
    /// 还剩几刻。
    left: i64,
    /// 上一刻多宽。
    before: f64,
}

impl Moving {
    fn size(&self) -> f64 {
        let done = (self.ticks - self.left) as f64 / self.ticks as f64;
        if done < 1.0 { self.from + done * (self.to - self.from) } else { self.to }
    }
}

/// 世界边界。
#[derive(Clone, Debug, PartialEq)]
pub struct Border {
    x: f64,
    z: f64,
    size: f64,
    moving: Option<Moving>,
    /// 超出缓冲以后每格多少伤害。
    pub damage_per_block: f64,
    /// 出了边界多少格以内不受伤。
    pub safe_zone: f64,
    /// 离边界多近屏幕发红。
    pub warning_blocks: i32,
    /// 边界在变时，提前多少刻发红。
    pub warning_time: i32,
}

impl Default for Border {
    fn default() -> Self {
        Self { x: 0.0, z: 0.0, size: MAX_SIZE, moving: None, damage_per_block: 0.2, safe_zone: 5.0, warning_blocks: 5, warning_time: 300 }
    }
}

impl Border {
    pub fn bounds(&self) -> Bounds {
        Bounds::around(self.x, self.z, self.size)
    }

    /// 两刻之间的四条边，画画面用（`getMinX(partial)`）。
    pub fn bounds_at(&self, partial: f64) -> Bounds {
        let size = self.moving.map_or(self.size, |m| m.before + partial * (self.size - m.before));
        Bounds::around(self.x, self.z, size)
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x, self.z)
    }

    pub fn set_center(&mut self, x: f64, z: f64) {
        (self.x, self.z) = (x, z);
    }

    /// 现在多宽。
    pub fn size(&self) -> f64 {
        self.size
    }

    /// 马上变成这么宽，正在变的不变了。
    pub fn set_size(&mut self, size: f64) {
        (self.size, self.moving) = (size, None);
    }

    /// `lerpSizeBetween`：从 `from` 用 `ticks` 刻变到 `to`。
    pub fn lerp(&mut self, from: f64, to: f64, ticks: i64) {
        if from == to || ticks <= 0 {
            self.set_size(to);
        } else {
            (self.size, self.moving) = (from, Some(Moving { from, to, ticks, left: ticks, before: from }));
        }
    }

    /// 还要变几刻。
    pub fn lerp_time(&self) -> i64 {
        self.moving.map_or(0, |m| m.left)
    }

    /// 变完多宽。
    pub fn lerp_target(&self) -> f64 {
        self.moving.map_or(self.size, |m| m.to)
    }

    /// 每刻变多少格。
    pub fn lerp_speed(&self) -> f64 {
        self.moving.map_or(0.0, |m| (m.from - m.to).abs() / m.ticks as f64)
    }

    pub fn status(&self) -> Status {
        match self.moving {
            None => Status::Stationary,
            Some(m) if m.to < m.from => Status::Shrinking,
            Some(_) => Status::Growing,
        }
    }

    /// 走一刻。
    pub fn tick(&mut self) {
        if let Some(m) = &mut self.moving {
            m.left -= 1;
            m.before = self.size;
            self.size = m.size();
            if m.left <= 0 {
                self.set_size(self.lerp_target());
            }
        }
    }

    /// 离边界 `distance` 格时屏幕该多红，0 到 1（`Hud.extractVignette`）。
    pub fn warning(&self, distance: f64) -> f32 {
        let moving = (self.lerp_speed() * self.warning_time as f64).min((self.lerp_target() - self.size).abs());
        let near = (self.warning_blocks as f64).max(moving);
        let distance = distance as f32 as f64;
        if distance < near { (1.0 - (distance / near) as f32).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// 离边界 `distance` 格（在外面是负的）的玩家每次受多少伤害（`LivingEntity.baseTick`）。
    pub fn damage(&self, distance: f64) -> Option<f32> {
        hurt(distance, self.safe_zone, self.damage_per_block)
    }

    /// 存档里的样子（`WorldBorder.Settings.CODEC`）；全是默认值时是 None。
    pub fn save(&self) -> Option<Value> {
        (*self != Self::default()).then(|| {
            json!({
                "center_x": self.x, "center_z": self.z, "damage_per_block": self.damage_per_block, "safe_zone": self.safe_zone,
                "warning_blocks": self.warning_blocks, "warning_time": self.warning_time,
                "size": self.size, "lerp_time": self.lerp_time(), "lerp_target": self.lerp_target(),
            })
        })
    }

    /// 读 [`Self::save`] 存的；没有或读不懂就是默认的边界。
    pub fn restore(v: Option<&Value>) -> Self {
        let Some(v) = v else { return Self::default() };
        Self::read(v).unwrap_or_else(|| {
            world::log::warn("存档里的世界边界读不懂，用默认的".to_string());
            Self::default()
        })
    }

    fn read(v: &Value) -> Option<Self> {
        let num = |k: &str| v.get(k)?.as_f64();
        let int = |k: &str| i32::try_from(v.get(k)?.as_i64()?).ok();
        let center = |k: &str| num(k).filter(|c| c.abs() <= MAX_CENTER);
        let mut b = Self {
            x: center("center_x")?,
            z: center("center_z")?,
            size: num("size")?,
            moving: None,
            damage_per_block: num("damage_per_block")?,
            safe_zone: num("safe_zone")?,
            warning_blocks: int("warning_blocks")?,
            warning_time: int("warning_time")?,
        };
        let (left, to) = (v.get("lerp_time")?.as_i64()?, num("lerp_target")?);
        if left > 0 {
            b.lerp(b.size, to, left);
        }
        Some(b)
    }
}

/// 超出缓冲时每次受多少伤害。
pub(crate) fn hurt(distance: f64, safe_zone: f64, per_block: f64) -> Option<f32> {
    let dist = distance + safe_zone;
    (dist < 0.0 && per_block > 0.0).then(|| ((-dist * per_block).floor() as i32).max(1) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerps_and_stops() {
        let mut b = Border::default();
        b.lerp(100.0, 60.0, 20);
        assert_eq!((b.status(), b.size(), b.lerp_time()), (Status::Shrinking, 100.0, 20));
        (0..10).for_each(|_| b.tick());
        assert_eq!((b.size(), b.lerp_time(), b.lerp_speed()), (80.0, 10, 2.0));
        assert_eq!(b.bounds_at(0.5).max_x, 40.5, "画的时候在两刻之间");
        (0..20).for_each(|_| b.tick());
        assert_eq!((b.status(), b.size(), b.lerp_time()), (Status::Stationary, 60.0, 0));
    }

    #[test]
    fn saves_a_moving_border() {
        assert_eq!(Border::default().save(), None);
        let mut b = Border { damage_per_block: 1.5, safe_zone: 2.0, warning_blocks: 9, warning_time: 40, ..Border::default() };
        b.set_center(10.5, -20.0);
        b.lerp(100.0, 50.0, 100);
        (0..50).for_each(|_| b.tick());
        let mut back = Border::restore(b.save().as_ref());
        assert_eq!((back.size(), back.lerp_time(), back.lerp_target(), back.center()), (75.0, 50, 50.0, (10.5, -20.0)));
        assert_eq!((back.damage_per_block, back.safe_zone, back.warning_blocks, back.warning_time), (1.5, 2.0, 9, 40));
        (0..50).for_each(|_| back.tick());
        assert_eq!(back.size(), 50.0);
        assert_eq!(Border::restore(Some(&json!({ "size": 3 }))), Border::default(), "缺字段就是默认的");
    }

    #[test]
    fn walls_only_near_and_inside() {
        let b = Bounds::around(0.0, 0.0, 19.0);
        let n = |x: f64| {
            let (p, mut out) = (DVec3::new(x, 0.0, 0.0), Vec::new());
            b.walls(p, &Aabb::at_feet(p, 0.6, 1.8), &mut out);
            out.len()
        };
        assert_eq!((n(0.0), n(8.0), n(10.4), n(10.6)), (0, 4, 4, 0));
        assert_eq!(b.clip(DVec3::ZERO, DVec3::new(20.0, 3.0, 1.0)).map(|p| (p.x < 9.5, p.x > 9.49, p.y)), Some((true, true, 3.0)));
        assert_eq!(b.clip(DVec3::new(20.0, 0.0, 0.0), DVec3::ZERO), None, "从外面往里不挡");
    }

    #[test]
    fn warning_and_damage() {
        let mut b = Border::default();
        assert_eq!((b.warning(6.0), b.warning(4.0), b.warning(1.0), b.warning(-3.0)), (0.0, 1.0 - 0.8, 1.0 - 0.2, 1.0));
        assert_eq!((b.damage(-4.0), b.damage(-6.0), b.damage(-30.0)), (None, Some(1.0), Some(5.0)));
        b.damage_per_block = 0.0;
        assert_eq!(b.damage(-30.0), None);
        // 每刻缩 0.5 格、警告 300 刻：150 格以内就红；还差的不到这么多时按还差的算
        b.lerp(1000.0, 500.0, 1000);
        assert!(b.warning(100.0) > 0.0 && b.warning(151.0) == 0.0);
        b.lerp(1000.0, 980.0, 40);
        assert!(b.warning(19.0) > 0.0 && b.warning(21.0) == 0.0);
    }
}
