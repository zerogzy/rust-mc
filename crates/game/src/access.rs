//! 权威代码看世界、改世界的口子。

use glam::{DVec3, IVec3};
use sim::collide::Blocks;
use sim::level::{Level, View};
use sim::place::Edits;
use world::BlockId;
use world::climate::Climate;

/// 能改方块的世界。读的那一半几条线程会同时用，见 [`View`]。
pub trait EditWorld: Blocks + Sync {
    /// 一次写一批。返回有没有真的改。
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool;
    /// 换成 `to` 这个世界的方块（openspec 变更 level-set D1）。没有它是 false，什么也不动；只有一个世界的不用管。
    fn turn_to(&mut self, _to: world::Identifier) -> bool {
        false
    }
    /// 没有玩家的世界收列和算光用。测试用的简易世界没有后台任务。
    fn secondary_store(&mut self) -> Option<(&mut world::chunks::ChunkStore, &mut world::stream::Lights)> {
        None
    }
    /// (天空光, 方块光)。
    fn light(&self, _p: IVec3) -> [u8; 2] {
        [15, 0]
    }
    /// 从天上往下第一个挡东西的方块上面一格的 y。
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        self.height().end()
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        Climate::PLAINS
    }
    /// 这一格的群系（`LevelReader.getBiome`）。None = 这个世界按气候带，没有群系。
    fn biome_at(&self, _p: IVec3) -> Option<world::BiomeKey> {
        None
    }
    /// 这个世界的群系数据；没有群系的世界是 None。
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        None
    }

    fn spawn_boxes(&self, _cx: i32, _cz: i32) -> &[world::biome::SpawnBox] {
        &[]
    }
    fn is_biome(&self, _p: IVec3, _name: &str) -> Option<bool> {
        None
    }
    fn biomes(&self, _x: i32, _z: i32) -> Option<u16> {
        Some(world::terrain_gen::biome::CLAY_PAN)
    }
    /// 这一列天然的蜂巢。
    fn nests(&self, _cx: i32, _cz: i32) -> Vec<IVec3> {
        Vec::new()
    }
    /// 这一列哪些区段有会随机变化的方块。
    fn growing(&self, _cx: i32, _cz: i32) -> u128 {
        0
    }
    /// 细到每一格的，见 `sim::level::View::growing_cells`。
    fn growing_cells(&self, _cx: i32, _cz: i32) -> Option<&world::growing::Growing> {
        None
    }
    /// 这个世界的地形（命令找结构、放结构用）。
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        None
    }
    /// 一整列的方块（命令找兴趣点用）；没加载是 None。
    fn column(&self, _cx: i32, _cz: i32) -> Option<std::sync::Arc<world::Column>> {
        None
    }
    /// 同 [`Self::column`]，没加载就当场生成一份只读的（要几毫秒，只给命令用）。
    fn peek(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.column(cx, cz)
    }
}

/// 这个点在水里还是岩浆里（相机用）。
pub fn fluid_at(w: &impl Blocks, p: DVec3) -> Option<sim::fluid::Fluid> {
    let c = p.floor().as_ivec3();
    let get = |q: IVec3| w.block(q.x, q.y, q.z);
    sim::fluid::fluid_of(get(c)).filter(|_| p.y < c.y as f64 + sim::fluid::height(&get, c) as f64)
}

/// 给模拟看的世界。
pub struct Sight<'a, W>(pub &'a W);

impl<W: EditWorld> View for Sight<'_, W> {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.block(p.x, p.y, p.z)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.0.light(p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.0.column_loaded(cx * 16, cz * 16)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.0.growing(cx, cz)
    }
    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&world::growing::Growing> {
        self.0.growing_cells(cx, cz)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.0.roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        self.0.climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.0.biome_at(p)
    }
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.0.biome_data()
    }
    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.0.spawn_boxes(cx, cz)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.0.biomes(x, z)
    }
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        self.0.nests(cx, cz)
    }
    fn blocks_in(&self, cx: i32, cz: i32, want: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
        self.0.column(cx, cz).map_or_else(Vec::new, |c| sim::level::blocks_in_column(&c, cx, cz, want))
    }
}

/// 不管是哪一种世界，一律转发（界面拿着的口子用）。`Blocks`、`EditWorld` 加方法时这里也要加。
pub struct Any<'a>(pub &'a mut dyn EditWorld);

impl Blocks for Any<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.block(x, y, z)
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.column_loaded(x, z)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
    fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        self.0.ceiling(x, z)
    }
    fn open(&self, p: DVec3) -> bool {
        self.0.open(p)
    }
    fn extra(&self, region: &sim::Aabb, out: &mut Vec<sim::Aabb>) {
        self.0.extra(region, out)
    }
    fn solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.0.solid(x, y, z)
    }
    fn collision_top(&self, x: i32, y: i32, z: i32) -> Option<f32> {
        self.0.collision_top(x, y, z)
    }
}

impl EditWorld for Any<'_> {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.apply(list)
    }
    fn turn_to(&mut self, to: world::Identifier) -> bool {
        self.0.turn_to(to)
    }
    fn secondary_store(&mut self) -> Option<(&mut world::chunks::ChunkStore, &mut world::stream::Lights)> {
        self.0.secondary_store()
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.0.light(p)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.0.roof(x, z)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        self.0.climate(x, z)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.0.biome_at(p)
    }
    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.0.biome_data()
    }
    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.0.spawn_boxes(cx, cz)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }
    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.0.biomes(x, z)
    }
    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        self.0.nests(cx, cz)
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.0.growing(cx, cz)
    }
    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&world::growing::Growing> {
        self.0.growing_cells(cx, cz)
    }
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        self.0.terrain()
    }
    fn column(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.0.column(cx, cz)
    }
    fn peek(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.0.peek(cx, cz)
    }
}

/// 在一批改动上做点什么，写回世界。
pub fn edit<R>(w: &mut impl EditWorld, lv: &mut Level, f: impl FnOnce(&mut Edits) -> R) -> R {
    let (r, list) = {
        let v = Sight(&*w);
        let mut e = Edits::new(&v, lv);
        let r = f(&mut e);
        e.flush();
        (r, e.finish())
    };
    if !list.is_empty() {
        w.apply(&list);
    }
    r
}

pub use sim::item::weapon;
