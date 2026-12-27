// 照抄原版 26.3 net/minecraft/server/level/PlayerSpawnFinder.java 和 net/minecraft/server/MinecraftServer.java 的 setInitialSpawn
// 改动：世界边界、冒险模式、奖励箱不做；候选区块没加载时下一帧再来，不用票据。
// 站不站得住看实体碰撞箱（`getCollisionShape`）：模组让树叶不挡人时，这里也看不见树叶（passable-foliage-mod design.md D4）。

use glam::{DVec3, IVec3};
use sim::collide::{self, Aabb, Blocks};
use std::cell::RefCell;
use std::sync::Arc;
use world::blocks::{flag, reg};
use world::terrain_gen::Terrain;
use world::{AIR, BlockId, Column, LevelHeight};

/// 出生半径（`GameRules.RESPAWN_RADIUS` 的默认值）。
pub const RADIUS: i32 = 10;
/// 一个区块也没找到时的高度（`ChunkGenerator.getSpawnHeight`）。
const SPAWN_HEIGHT: i32 = 64;
/// 最多试多少个候选（`ABSOLUTE_MAX_ATTEMPTS`）。
const MAX_ATTEMPTS: i32 = 1024;

/// 刚生成、还没人动过的地形，一次看一列。
struct Fresh<'a> {
    terrain: &'a Terrain,
    last: RefCell<Option<((i32, i32), Arc<Column>)>>,
}

impl Blocks for Fresh<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if !self.height().contains(y) {
            return AIR;
        }
        let c = (x >> 4, z >> 4);
        let mut last = self.last.borrow_mut();
        if last.as_ref().is_none_or(|l| l.0 != c) {
            let col = loop {
                match self.terrain.column(c.0, c.1, 0) {
                    Some(col) => break col,
                    None => std::thread::sleep(std::time::Duration::from_millis(10)),
                }
            };
            *last = Some((c, col));
        }
        last.as_ref().unwrap().1.get((x & 15) as usize, y, (z & 15) as usize)
    }

    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }

    fn height(&self) -> LevelHeight {
        self.terrain.height()
    }
}

/// 新世界的世界出生点。None = 这种世界没有，玩家从原点往外找干地。
pub fn world_spawn(terrain: &Terrain) -> Option<IVec3> {
    let (ox, oz) = terrain.origin()?;
    let w = Fresh { terrain, last: RefCell::new(None) };
    let (mut x, mut z, mut dx, mut dz) = (0, 0, 0, -1);
    for _ in 0..11 * 11 {
        if (-5..=5).contains(&x) && (-5..=5).contains(&z) {
            let (x0, z0) = ((ox + x) * 16, (oz + z) * 16);
            if let Some(p) = (0..256).find_map(|i| standing(&w, x0 + i / 16, z0 + i % 16)) {
                return Some(p);
            }
        }
        if x == z || x < 0 && x == -z || x > 0 && x == 1 - z {
            (dx, dz) = (-dz, dx);
        }
        (x, z) = (x + dx, z + dz);
    }
    Some(IVec3::new(ox * 16 + 8, SPAWN_HEIGHT, oz * 16 + 8))
}

/// 这一柱上站得住的地方（`getLevelRespawnPos`），没有就是 None。
fn standing(w: &impl Blocks, x: i32, z: i32) -> Option<IVec3> {
    let r = reg();
    // 高度图 MOTION_BLOCKING：最高的挡路方块或液体。原版接着用另外两张高度图排除水面，和下面碰到液体就停是一回事，不写
    let top = w.height().ys().rev().find(|&y| {
        let s = r.state(w.block(x, y, z));
        s.flag(flag::BLOCKS_MOTION) || s.fluid != 0
    })?;
    for y in (w.height().min_y()..=top + 1).rev() {
        let id = w.block(x, y, z);
        if r.state(id).fluid != 0 {
            return None;
        }
        if full_top(collide::solid_boxes(id)) {
            return Some(IVec3::new(x, y + 1, z));
        }
    }
    None
}

/// 顶面是不是整格（`Block.isFaceFull(shape, UP)`）：顶到格子上边的那些箱子盖不盖得满。
fn full_top(boxes: &[world::blocks::Box6]) -> bool {
    let mut left = 256;
    for i in 0..256 {
        let at = [(i % 16) as f32 / 16.0 + 1.0 / 32.0, (i / 16) as f32 / 16.0 + 1.0 / 32.0];
        left -= boxes.iter().any(|b| b[4] == 1.0 && b[0] <= at[0] && at[0] <= b[3] && b[2] <= at[1] && at[1] <= b[5]) as i32;
    }
    left == 0
}

/// 站在这一格里，身体不碰方块也不碰液体（`noCollisionNoLiquid`）。
fn fits(w: &impl Blocks, p: IVec3) -> bool {
    let body = Aabb::at_feet(bottom_center(p), sim::player::WIDTH, 1.8);
    let wet = |y| reg().state(w.block(p.x, y, p.z)).fluid != 0;
    !wet(p.y) && !wet(p.y + 1) && collide::no_collision(w, &body, Default::default())
}

fn bottom_center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// 在世界出生点周围给玩家找落脚的地方（`PlayerSpawnFinder`）。
#[derive(Clone, Debug)]
pub struct Search {
    center: IVec3,
    /// 从第几个候选开始。
    offset: i32,
    /// 试过几个了。
    tried: i32,
    /// 出生半径（规则 `respawn_radius`）。
    radius: i32,
    /// 高度还不知道：那一列加载好了先落到地面上。
    drop: bool,
}

/// 世界出生点在世界边界外面时换成边界的中心，高度不管。
pub fn inside(p: IVec3, border: &sim::border::Border) -> IVec3 {
    if border.bounds().has_block(p) {
        return p;
    }
    let (x, z) = border.center();
    IVec3::new(x.floor() as i32, p.y, z.floor() as i32)
}

/// 半径是 `radius` 时的边长、候选数、每次跳过几个（和候选数互质，每个恰好轮到一次）。
const fn layout(radius: i32) -> (i32, i32, i32) {
    // 算候选数时边长到 33 就够了（33² 已经超过上限 1024），再大平方会溢出
    let side = if radius >= 16 { 33 } else { radius * 2 + 1 };
    let candidates = if side * side < MAX_ATTEMPTS { side * side } else { MAX_ATTEMPTS };
    (radius * 2 + 1, candidates, if candidates <= 16 { candidates - 1 } else { 17 })
}

#[cfg(test)]
const CANDIDATES: i32 = layout(RADIUS).1;
#[cfg(test)]
const STRIDE: i32 = layout(RADIUS).2;

impl Search {
    /// `random` 决定从哪个候选开始，什么数都行。
    pub fn new(center: IVec3, random: i32) -> Self {
        Self::within(center, random, RADIUS)
    }

    /// 同 [`Self::new`]，半径照规则 `respawn_radius`。
    pub fn within(center: IVec3, random: i32, radius: i32) -> Self {
        let radius = radius.clamp(0, 29_999_984);
        Self { center, offset: random.rem_euclid(layout(radius).1), tried: 0, radius, drop: false }
    }

    /// 同 [`Self::within`]，不出世界边界：`center` 在外面时改成边界中心那一列的地面（`getWorldBorderAdjustedRespawnData`），
    /// 半径不超过它到边界的距离，最少 1（`PlayerSpawnFinder.findSpawn`）。
    pub fn inside(center: IVec3, random: i32, radius: i32, border: &sim::border::Border) -> Self {
        let edge = border.bounds();
        let at = inside(center, border);
        let left = edge.distance(at.x as f64, at.z as f64).floor() as i32;
        let radius = if left <= 1 { 1 } else { radius.max(0).min(left) };
        Self { drop: at != center, ..Self::within(at, random, radius) }
    }

    /// 接着找。None = 要看的列还没加载，下一帧再来。
    pub fn run(&mut self, w: &impl Blocks) -> Option<DVec3> {
        if self.drop {
            let IVec3 { x, z, .. } = self.center;
            if !w.column_loaded(x, z) {
                return None;
            }
            // 高度图 MOTION_BLOCKING
            let blocks = |y: &i32| {
                let s = reg().state(w.block(x, *y, z));
                s.flag(flag::BLOCKS_MOTION) || s.fluid != 0
            };
            self.center.y = w.height().ys().rev().find(blocks).map_or(w.height().min_y(), |y| y + 1);
            self.drop = false;
        }
        let (side, candidates, stride) = layout(self.radius);
        while self.tried < candidates {
            let i = (self.offset as i64 + stride as i64 * self.tried as i64) % candidates as i64;
            let (x, z) = (self.center.x + (i % side as i64) as i32 - self.radius, self.center.z + (i / side as i64) as i32 - self.radius);
            if !w.column_loaded(x, z) {
                return None;
            }
            self.tried += 1;
            if let Some(p) = standing(w, x, z).filter(|&p| fits(w, p)) {
                return Some(bottom_center(p));
            }
        }
        w.column_loaded(self.center.x, self.center.z).then(|| bottom_center(fixup(w, self.center)))
    }
}

/// 这一柱上离 `p` 最近的放得下身子的高度（`fixupSpawnHeight`）。
fn fixup(w: &impl Blocks, mut p: IVec3) -> IVec3 {
    let h = w.height();
    while !fits(w, p) && p.y < h.max_y() {
        p.y += 1;
    }
    p.y -= 1;
    while fits(w, p) && p.y > h.min_y() {
        p.y -= 1;
    }
    p.y += 1;
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_visited_once() {
        let mut seen: Vec<i32> = (0..CANDIDATES).map(|k| (5 + STRIDE * k) % CANDIDATES).collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..CANDIDATES).collect::<Vec<_>>());
    }

    /// y < 60 是石头，上面一摞 `pile`。
    struct Pile(Vec<BlockId>);

    impl Blocks for Pile {
        fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
            if y < 60 { world::STONE } else { self.0.get(y as usize - 60).copied().unwrap_or(AIR) }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    /// 规则 `respawn_radius` 的最大值也算得出来，不溢出。
    #[test]
    fn largest_radius_does_not_overflow() {
        let at = Search::within(IVec3::new(-100, 64, 100), i32::MAX, i32::MAX).run(&Pile(Vec::new()));
        assert_eq!(at.map(|p| p.y), Some(60.0));
    }

    /// 睡莲不挡路，高度图看不出下面是水，要往下找时碰到水才知道。
    #[test]
    fn no_standing_over_water() {
        let id = |name: &str| world::id_of(name).unwrap();
        let (water, pad, leaves) = (world::terrain_gen::water(), id("minecraft:lily_pad"), id("minecraft:oak_leaves"));
        let at = |pile: &[BlockId]| standing(&Pile(pile.to_vec()), 0, 0).map(|p| p.y);
        assert_eq!(at(&[]), Some(60));
        assert_eq!(at(&[water, water]), None);
        assert_eq!(at(&[water, pad]), None);
        assert_eq!(at(&[AIR, AIR, leaves]), Some(63));
        assert_eq!(at(&[water, AIR, leaves]), Some(63));
    }

    #[test]
    fn tops_that_hold_a_player() {
        let top = |name: &str| full_top(reg().collision(world::id_of(name).unwrap()));
        assert!(top("minecraft:stone") && top("minecraft:oak_leaves"));
        assert!(!top("minecraft:poppy") && !top("minecraft:oak_fence") && !top("minecraft:cactus"));
    }
}
