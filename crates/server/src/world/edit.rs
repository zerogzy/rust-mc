//! 没有画面的世界：方块一份、光照一份（openspec 变更 dedicated-world D2）。单人的那一份带着网格，见客户端的 `WorldEdit`。

use game::access::EditWorld;
use glam::IVec3;
use sim::collide::Blocks;
use std::sync::Arc;
use world::chunks::{Center, ChunkStore};
use world::climate::Climate;
use world::lights::{Lights, Lit};
use world::terrain_gen::Terrain;
use world::{BlockId, Column, LevelHeight};

/// 拿得到区块仓库的世界：存档要写它的改动。
pub trait Stored: EditWorld {
    fn store_mut(&mut self) -> &mut ChunkStore;
}

impl Stored for StoreEdit {
    fn store_mut(&mut self) -> &mut ChunkStore {
        &mut self.store
    }
}

pub struct StoreEdit {
    pub store: ChunkStore,
    /// 刷怪、作物、草要读。连进来的客户端自己算；单人的画面用同一份（[`Self::screen`]）。
    lights: Lights,
    /// 有同进程的画面要看算好的光照、地表变化和改过的列（单人），留着等它取走。
    pub screen: bool,
    centers: Vec<Center>,
    /// 上一次 [`Self::update`] 各段花了多久。
    pub laps: profile::Laps,
}

impl StoreEdit {
    pub fn new(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> StoreEdit {
        let height = terrain.height();
        let lights = Lights::new(height, pools.clone()).with_skylight(terrain.stem().dimension.has_skylight);
        StoreEdit { store: ChunkStore::new(terrain, view, pools), lights, screen: false, centers: Vec::new(), laps: Default::default() }
    }

    pub fn lights(&self) -> &Lights {
        &self.lights
    }

    /// 取走算好的光照。
    pub fn take_lit(&mut self) -> Vec<Lit> {
        std::mem::take(&mut self.lights.out)
    }

    /// 两刻之间：中心照上一次的。改过方块的话要在 `store.out` 取走之前调，不然光照不知道。
    pub fn again(&mut self) {
        let centers = std::mem::take(&mut self.centers);
        // 一刻都没走过，还不知道在哪
        if !centers.is_empty() {
            self.update(&centers);
        }
    }

    /// 每刻一次：收生成好的列，补没有的，卸远的，光照跟上。之后 `store.out` 是这一刻的变化，由
    /// [`crate::Server::send_chunks`] 取走。
    pub fn update(&mut self, centers: &[Center]) {
        let mut since = std::time::Instant::now();
        self.laps.clear();
        self.store.update_all(centers);
        self.laps.split("chunks", &mut since);
        for change in &self.store.out {
            self.lights.apply(change, &self.store);
        }
        let at: Vec<_> = centers.iter().map(|c| c.col).collect();
        self.lights.update_all(&at, &self.store);
        self.laps.split("light", &mut since);
        centers.clone_into(&mut self.centers);
        // 物理在客户端，看它自己收到的
        self.store.changed.clear();
        if !self.screen {
            self.lights.out.clear();
            self.store.top_changes.clear();
            self.store.touched.clear();
        }
    }

    /// 要的列都有了，光照也算好了（测试等它）。
    pub fn lit(&self) -> bool {
        self.lights.settled(&self.store)
    }

    /// `center` 周围 `radius` 列都有了，光照窗口里的都算过一次。和 [`Self::lit`] 不一样：草、水一直在改方块，
    /// 人多时总有几列正在重算，等不到一件不剩的时候。
    pub fn filled(&self, center: (i32, i32), radius: i32) -> bool {
        // 光照窗口往正方向少一列
        let near = radius.min(world::lights::LIGHT_WINDOW / 2 - 1);
        // 列是按圆形加载的，四个角上本来就没有
        let mut around = (-radius..=radius).flat_map(|dz| (-radius..=radius).map(move |dx| (dx, dz))).filter(|&(dx, dz)| dx * dx + dz * dz <= radius * radius);
        around.all(|(dx, dz)| {
            let (x, z) = (center.0 + dx, center.1 + dz);
            self.store.column_loaded(x * 16, z * 16) && (dx.abs().max(dz.abs()) > near || self.lights.column(x, z).is_some())
        })
    }
}

impl Blocks for StoreEdit {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if !self.store.height().contains(y) {
            return world::AIR;
        }
        self.store.block(x, y, z).unwrap_or(world::AIR)
    }

    fn height(&self) -> LevelHeight {
        self.store.height()
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.store.column_loaded(x, z)
    }
}

impl EditWorld for StoreEdit {
    fn turn_to(&mut self, to: world::Identifier) -> bool {
        self.store.turn_to(to, &mut self.lights)
    }

    fn secondary_store(&mut self) -> Option<(&mut ChunkStore, &mut Lights)> {
        Some((&mut self.store, &mut self.lights))
    }

    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.store.set_blocks(list)
    }

    fn light(&self, p: IVec3) -> [u8; 2] {
        let (sky, block) = self.lights.light_at(p.x, p.y, p.z);
        [sky, block]
    }

    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.store.growing(cx, cz)
    }

    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&world::growing::Growing> {
        self.store.growing_cells(cx, cz)
    }

    fn terrain(&self) -> Option<&Terrain> {
        Some(self.store.terrain())
    }

    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.store.column(cx, cz)
    }

    fn peek(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.store.peek(cx, cz)
    }

    fn roof(&self, x: i32, z: i32) -> i32 {
        self.store.roof(x, z)
    }

    fn climate(&self, x: i32, z: i32) -> Climate {
        self.store.climate(x, z)
    }

    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.store.biome_at(p)
    }

    fn biome_data(&self) -> Option<&std::sync::Arc<world::biome::Biomes>> {
        self.store.biome_data()
    }

    fn spawn_boxes(&self, cx: i32, cz: i32) -> &[world::biome::SpawnBox] {
        self.store.spawn_boxes(cx, cz)
    }

    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        self.store.is_biome(p, name)
    }

    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.store.biomes(x, z)
    }

    fn nests(&self, cx: i32, cz: i32) -> Vec<IVec3> {
        self.store.nests(cx, cz)
    }
}
