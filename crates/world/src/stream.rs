//! 区块流式加载：把三块串在一起的薄壳，单人（两端在同一个进程）时用。
//!
//! - [`ChunkStore`]（chunks.rs）：数据那一半，服务端要的。生成、改方块、玩家的改动、要存的区域。
//! - [`Lights`]（lights.rs）：光照窗口里各列的光照，从数据那一半读方块，只算一遍。
//! - [`Mesher`]（mesher.rs）：网格那一半，客户端要的。自己的一份列数据、网格、交给渲染端的队列。
//!
//! 三块之间不互相拿引用，只递两种东西：数据那一半出的 [`Change`]、光照出的 [`crate::lights::Lit`]，都在这里转手。
//! 以后数据和光照搬进服务端对象，这里转手的就是通道两头的收和发。

use crate::terrain_gen::Terrain;
use crate::*;
use std::collections::HashMap;
use std::sync::Arc;

use crate::wire::View;

pub use crate::chunks::{Center, Change, ChunkStore, ColumnEdits, Columns, RETRY, opened};
pub use crate::lights::{LIGHT_WINDOW, Lights, Lit, in_light_window};
pub use crate::mesher::{Event, Mesher};

pub struct Streamer {
    pub store: ChunkStore,
    pub lights: Lights,
    pub mesh: Mesher,
    /// 数据的变化由调用方从 `store.out` 取走、经连接递给客户端，再用 [`Self::receive`] 交回来（游戏里就是这样，
    /// openspec 变更 chunk-replica）。false = 在这里直接转手。
    pub wired: bool,
    /// 局域网来客各在哪：他们周围也加载、也算光照，网格不管（openspec 变更 lan-guests）。
    pub others: Vec<Center>,
    had_others: bool,
    lit_directly: bool,
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let height = terrain.height();
        let lights = Lights::new(height, pools.clone()).with_skylight(terrain.stem().dimension.has_skylight);
        Self { store: ChunkStore::new(terrain, view, pools.clone()), lights, mesh: Mesher::new(height, view, pools), wired: false, others: Vec::new(), had_others: false, lit_directly: false }
    }

    /// 有来客时，本人周围的那一片（加载着的不会更远）；没有来客是 None，加载着的都是本人的。
    pub fn near(&self) -> Option<View> {
        let center = self.store.center().filter(|_| !self.others.is_empty())?;
        Some(View { center, radius: self.store.view() + 2 })
    }

    /// 取走 `store.out` 之前调：有来客时递给本人的只是一部分，光照直接看全部的变化，接着的那次 [`Self::receive`]
    /// 不再看。来客刚走光的那一次也这样：他周围卸掉的列不会递过来。
    pub fn light_others(&mut self) {
        let now = !self.others.is_empty();
        self.lit_directly = std::mem::replace(&mut self.had_others, now) || now;
        if self.lit_directly {
            for change in &self.store.out {
                self.lights.apply(change, &self.store);
            }
        }
    }

    /// 连着别的服务器：数据只由 [`Self::receive`] 收，自己不生成、不卸（openspec 变更 remote-world）。
    pub fn receiver(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let mut s = Self::new(terrain, view, pools);
        s.store.receives = true;
        s.wired = true;
        s
    }

    /// 单人的服务端在另一条线程上：同 [`Self::receiver`]，但地形是真的，光照、改动和地表变化由它给（[`Self::give`]），
    /// 自己不算（openspec 变更 server-thread）。
    pub fn beside(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let mut s = Self::receiver(terrain, view, pools);
        (s.store.told, s.lights.given) = (true, true);
        s
    }

    /// 收服务端算好的。它说的那些列要已经用 [`Self::receive`] 收过了。
    pub fn give(&mut self, lights: Vec<Lit>, tops: Vec<(i32, i32, i32, BlockId)>, edits: Vec<((i32, i32), Arc<ColumnEdits>)>) {
        for lit in lights {
            self.lights.accept(lit);
        }
        self.relay_lights();
        self.store.top_changes.extend(tops);
        self.store.accept_edits(edits);
    }

    fn relay(&mut self) {
        if !self.wired {
            let changes = std::mem::take(&mut self.store.out);
            self.receive(changes);
        }
    }

    /// 数据那一半发生的事递给光照和网格，算好的光照递给网格。
    pub fn receive(&mut self, changes: impl IntoIterator<Item = Change>) {
        let direct = std::mem::take(&mut self.lit_directly);
        for change in changes {
            if self.store.receives {
                self.store.accept(&change);
            }
            if !direct {
                self.lights.apply(&change, &self.store);
                self.mesh.apply(change);
                continue;
            }
            // 来客周围的列早就算过光照，现在才到本人手里：算好的补给网格
            let lit = match &change {
                Change::Load(c, _) => self.lights.lit(*c),
                _ => None,
            };
            self.mesh.apply(change);
            if let Some(lit) = lit {
                self.mesh.light(lit);
            }
        }
        self.relay_lights();
    }

    fn relay_lights(&mut self) {
        for lit in self.lights.out.drain(..) {
            self.mesh.light(lit);
        }
    }

    /// 每帧调用一次。`cam_col` 是相机所在的列坐标，speed = 水平速度（格/秒）。`wired` 时改成调
    /// [`Self::update_data`]、递变化、[`Self::update_view`]。
    pub fn update(&mut self, cam_col: (i32, i32), speed: (f64, f64)) {
        self.update_data(cam_col, speed);
        self.relay();
        self.update_view(cam_col, speed);
    }

    /// 每帧的前一半：收生成好的列，补没有的，卸出了范围的。
    pub fn update_data(&mut self, cam_col: (i32, i32), speed: (f64, f64)) {
        let mut centers = vec![Center { col: cam_col, speed }];
        centers.extend(&self.others);
        self.store.update_all(&centers);
    }

    /// 每帧的后一半：光照和网格。
    pub fn update_view(&mut self, cam_col: (i32, i32), speed: (f64, f64)) {
        let mut centers = vec![cam_col];
        centers.extend(self.others.iter().map(|c| c.col));
        self.lights.update_all(&centers, &self.store);
        self.relay_lights();
        self.mesh.update(cam_col, speed);
    }

    pub fn view(&self) -> i32 {
        self.store.view()
    }

    /// 运行中改视距：多的卸掉，少的接着补。
    pub fn set_view(&mut self, view: i32) {
        self.store.set_view(view);
        self.mesh.set_view(view);
        self.relay();
    }

    /// 网格的做法换了（[`crate::mesh::set_split`]）：做过的、正在做的都重来，近的先做。
    pub fn remesh(&mut self) {
        self.mesh.remesh();
    }

    pub fn terrain(&self) -> &Arc<Terrain> {
        self.store.terrain()
    }

    /// 世界从哪一层到哪一层。
    #[inline]
    pub fn height(&self) -> LevelHeight {
        self.store.height()
    }

    pub fn edits(&self) -> &HashMap<(i32, i32), Arc<ColumnEdits>> {
        self.store.edits()
    }

    /// 读档：放进改动（必须在第一次 update 之前）。
    pub fn load_edits(&mut self, edits: HashMap<(i32, i32), Arc<ColumnEdits>>) {
        self.store.load_edits(edits);
    }

    /// 算出远景要用的地表变化：只管 reach 格以内的，后台一批一批做。
    pub fn far_tops(&mut self, reach: i32) {
        self.store.far_tops(reach);
    }

    /// 改一个方块，返回是否真的改了。
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: BlockId) -> bool {
        self.set_blocks(&[([x, y, z], id)])
    }

    /// 一次改一批方块（门、双高植物、连带变形的邻居）。受影响的区段当场重新网格化；这一列和周围 8 列的光照
    /// 丢给大核重算，网格先扣着，等光照回来一起交给渲染端（最多等 100 ms）。返回是否真的改了。
    pub fn set_blocks(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        let hit = self.store.set_blocks(list);
        self.relay();
        hit
    }

    /// 这一格先别画进网格（true），或者放回去。
    pub fn hide(&mut self, p: [i32; 3], hide: bool) {
        self.mesh.hide(p, hide);
    }

    /// 这一格画成别的方块，见 [`Mesher::cover`](crate::mesher::Mesher::cover)。
    pub fn cover(&mut self, p: [i32; 3], id: Option<BlockId>) {
        self.mesh.cover(p, id);
    }

    /// 换一批强制加载的列；不再强制、又在视距外的卸掉。
    pub fn set_forced(&mut self, forced: std::collections::HashSet<(i32, i32)>) {
        self.store.set_forced(forced);
        self.relay();
    }

    /// 视距内的列是否全部网格化完、没有在途任务。
    pub fn settled(&self) -> bool {
        self.mesh.settled()
    }

    /// 这一列的网格做好了没有。
    pub fn meshed(&self, cx: i32, cz: i32) -> bool {
        self.mesh.meshed(cx, cz)
    }

    /// 世界坐标取方块；没加载的地方返回 None。
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.store.block(x, y, z)
    }

    /// 某格的 (天空光, 方块光) 等级。光照窗口外 / 没算好：当露天 (15, 0)；不透明方块里面是 (0, 0)。
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        self.lights.light_at(x, y, z)
    }

    /// 一列的方块（带玩家改动和挖开后露出来的矿）。None = 还没加载（不是空气）。给物理线程读地形用。
    pub fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.store.column(cx, cz)
    }

    /// 见 [`ChunkStore::peek`]。
    pub fn peek(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.store.peek(cx, cz)
    }

    pub fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.store.column_loaded(x, z)
    }

    /// 玩家在这一列里动过的最高的方块（没动过 = 世界最低一层）。
    pub fn edit_top(&self, x: i32, z: i32) -> i32 {
        self.store.edit_top(x, z)
    }

    /// 光照窗口里算好的光照（相机上下换了一段高度，显卡上要重传）。
    pub fn lights(&self) -> Vec<([i32; 2], Arc<crate::light::ColumnLight>)> {
        self.lights.lights()
    }

    /// 这一格从天上往下数，第一个挡东西的方块（或水面）上面一格的 y（Heightmap MOTION_BLOCKING）。整列都不挡 = 世界最低
    /// 一层；没加载 = 世界顶。
    pub fn roof(&self, x: i32, z: i32) -> i32 {
        self.store.roof(x, z)
    }

    pub fn nests(&self, cx: i32, cz: i32) -> Vec<glam::IVec3> {
        self.store.nests(cx, cz)
    }

    /// 这一列的生物群系标签（terrain_gen::biome）。
    pub fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.store.biomes(x, z)
    }

    /// 见 [`crate::chunks::ChunkStore::biome_at`]。
    pub fn biome_at(&self, p: glam::IVec3) -> Option<levelgen::BiomeKey> {
        self.store.biome_at(p)
    }

    pub fn biome_data(&self) -> Option<&std::sync::Arc<crate::biome::Biomes>> {
        self.store.biome_data()
    }

    pub fn spawn_boxes(&self, cx: i32, cz: i32) -> &[crate::biome::SpawnBox] {
        self.store.spawn_boxes(cx, cz)
    }

    /// 这一格的群系是不是 `name`（群系名或 `#标签`）。None = 这个世界按气候带，没有群系。
    pub fn is_biome(&self, p: glam::IVec3, name: &str) -> Option<bool> {
        self.store.is_biome(p, name)
    }

    pub fn climate(&self, x: i32, z: i32) -> crate::climate::Climate {
        self.store.climate(x, z)
    }

    /// 这一列哪些区段里有会随机变化的方块（庄稼、草、树苗……），按列里的下标的位（[`LevelHeight::section_y`] 换成
    /// 区段 y）。没加载 = 0。
    pub fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.store.growing(cx, cz)
    }

    /// 同 [`crate::chunks::ChunkStore::growing_cells`]。
    pub fn growing_cells(&self, cx: i32, cz: i32) -> Option<&crate::growing::Growing> {
        self.store.growing_cells(cx, cz)
    }
}
