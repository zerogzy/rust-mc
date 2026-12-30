//! 客户端手里的方块实体：告示牌的字、家具和机器的样子、架子上摆的东西（openspec 变更 block-entity-sync）。
//! 服务端的那一半在 `server/src/sync/block_entity.rs`。

use glam::IVec3;
use protocol::Received;
use protocol::game::chunk::{ClientboundBlockEntities, ClientboundForgetLevelChunk, ClientboundLevelChanges};
use server::sync::block_entity::{List, Reader};
use sim::level::{BlockEntity, Level};
use std::sync::Arc;
use world::BlockId;
use world::blocks::reg;
use world::chunks::{Change, Columns};
use world::fast::{Map, Set};

struct Held {
    /// 哪种方块的。
    block: BlockId,
    data: Arc<BlockEntity>,
    /// 那一格现在是这种方块。画面按方块的种类取第几格、第几罐，对不上的给它会取过头。
    fits: bool,
}

/// 关着的箱子、炉子这些不在里面：外面看不出来的，服务端不发。
#[derive(Default)]
pub struct BlockEntities {
    map: Map<IVec3, Held>,
    /// 网络上来的由它读；单人的不用。
    reader: Reader,
    /// 影子 `Level` 里现在有哪些是从这里抄的；没抄着是 None。
    shown: Option<Set<IVec3>>,
    /// 抄过以后又变了的。没抄着时不记。
    dirty: Set<IVec3>,
    /// 每列里只由渲染器画的方块（旗帜）在哪，列到的时候找一遍：生成的结构里的没有数据，服务端不发，
    /// 照默认的画（vanilla-extra-banners design.md D2）。
    bare: Map<(i32, i32), Vec<IVec3>>,
}

/// 没有数据的方块实体。
static BLANK: std::sync::LazyLock<BlockEntity> = std::sync::LazyLock::new(BlockEntity::default);

/// 这一列里只由渲染器画的方块。先看每个区段的调色板，绝大多数区段看到这就完了。
fn drawn_by_renderer((cx, cz): (i32, i32), c: &world::Column) -> Vec<IVec3> {
    let mut out = Vec::new();
    for (i, s) in c.sections.iter().enumerate().filter_map(|(i, s)| Some((i, s.as_ref()?))) {
        if !s.palette().iter().any(|&id| sim::block_entity::renders_block(id)) {
            continue;
        }
        let low = IVec3::new(cx * 16, c.height.min_y() + i as i32 * 16, cz * 16);
        let at = |i: usize| low + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
        out.extend(s.iter().enumerate().filter(|(_, id)| sim::block_entity::renders_block(**id)).map(|(i, _)| at(i)));
    }
    out
}

fn fits(chunks: &impl Columns, p: IVec3, block: BlockId) -> bool {
    let of = |id| reg().block(id).name;
    chunks.column(p.x >> 4, p.z >> 4).is_some_and(|c| of(c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize)) == of(block))
}

impl BlockEntities {
    /// 只放一格的，画它的测试用。
    #[cfg(test)]
    pub fn only(p: IVec3, block: BlockId, data: BlockEntity) -> Self {
        let mut all = Self::default();
        all.map.insert(p, Held { block, data: Arc::new(data), fits: true });
        all
    }

    pub fn get(&self, p: IVec3) -> Option<&BlockEntity> {
        self.map.get(&p).filter(|h| h.fits).map(|h| &*h.data)
    }

    pub fn iter(&self) -> impl Iterator<Item = (IVec3, &BlockEntity)> {
        self.map.iter().filter(|(_, h)| h.fits).map(|(p, h)| (*p, &*h.data))
    }

    /// 要画的：[`Self::iter`] 的，加上没有数据、只由渲染器画的。后一种那格可能已经换了方块，画的时候照现在的方块看。
    pub fn drawn(&self) -> impl Iterator<Item = (IVec3, &BlockEntity)> {
        let bare = self.bare.values().flatten().filter(|p| self.get(**p).is_none());
        self.iter().chain(bare.map(|p| (*p, &*BLANK)))
    }

    pub fn clear(&mut self) {
        self.mark(self.map.keys().copied().collect());
        self.map.clear();
        self.bare.clear();
        self.reader = Reader::default();
    }

    fn mark(&mut self, changed: Vec<IVec3>) {
        if self.shown.is_some() {
            self.dirty.extend(changed);
        }
    }

    /// 连着别人的服务器时，收完包调：机器面板读的是影子 `Level` 里的方块实体，开着容器时抄进去，关了拿走
    /// （openspec 变更 net-screens D5）。平时不抄：地图上可能有几千个在变的。
    pub fn shadow(&mut self, open: bool, lv: &mut Level) {
        if !open {
            for p in self.shown.take().into_iter().flatten() {
                lv.entities.remove(&p);
            }
            self.dirty.clear();
            return;
        }
        let changed: Vec<IVec3> = if self.shown.is_some() { self.dirty.drain().collect() } else { self.map.keys().copied().collect() };
        let mut shown = self.shown.take().unwrap_or_default();
        for p in changed {
            match self.get(p) {
                Some(b) => {
                    lv.entities.insert(p, b.clone());
                    shown.insert(p);
                }
                None if shown.remove(&p) => _ = lv.entities.remove(&p),
                None => {}
            }
        }
        self.shown = Some(shown);
    }

    /// 拿 `at` 附近的方块实体去算点什么：影子 `Level` 里没有的先放进去，算完拿走。
    pub fn lend<R>(&self, at: IVec3, lv: &mut Level, f: impl FnOnce(&mut Level) -> R) -> R {
        // 多方块的数记在主方块上，最大的一边 18 格
        const REACH: i32 = 24;
        let near = self.iter().filter(|(p, _)| (*p - at).abs().max_element() <= REACH && !lv.entities.contains_key(p));
        let near: Vec<_> = near.map(|(p, b)| (p, b.clone())).collect();
        let lent: Vec<IVec3> = near.iter().map(|b| b.0).collect();
        lv.entities.extend(near);
        let r = f(lv);
        for p in lent {
            lv.entities.remove(&p);
        }
        r
    }

    /// 只看不拿：列没了，那一列的方块实体跟着没。
    pub fn columns(&mut self, p: &Received) {
        if let Some(f) = p.get::<ClientboundForgetLevelChunk>() {
            self.forget(|c| c == (f.pos[0], f.pos[1]));
        } else if let Some(list) = p.get::<ClientboundLevelChanges>().and_then(|c| c.changes.value::<Vec<Change>>()) {
            let gone: Vec<_> = list.iter().filter_map(|c| if let Change::Unload(c) = c { Some(*c) } else { None }).collect();
            if !gone.is_empty() {
                self.forget(|c| gone.contains(&c));
            }
        }
    }

    fn forget(&mut self, gone: impl Fn((i32, i32)) -> bool) {
        let list: Vec<IVec3> = self.map.keys().copied().filter(|p| gone((p.x >> 4, p.z >> 4))).collect();
        for p in &list {
            self.map.remove(p);
        }
        self.mark(list);
        self.bare.retain(|c, _| !gone(*c));
        self.reader.forget(gone);
    }

    /// 收一个包：不认的返回 `Ok(false)`，内容不对的返回原因。
    pub fn packet(&mut self, p: &Received, chunks: &impl Columns) -> Result<bool, String> {
        let Some(b) = p.get::<ClientboundBlockEntities>() else { return Ok(false) };
        let list = match b.body.value::<List>() {
            Some(list) => list,
            None => Arc::new(self.reader.read(b.body.bytes()).map_err(|e| e.0)?),
        };
        for (at, entity) in list.iter() {
            if (at[0] >> 4, at[2] >> 4) != (b.x, b.z) {
                return Err(format!("方块实体 {at:?} 不在列 ({}, {}) 里", b.x, b.z));
            }
            let at = IVec3::from(*at);
            self.mark(vec![at]);
            match entity {
                Some((block, data)) => _ = self.map.insert(at, Held { block: *block, data: data.clone(), fits: fits(chunks, at, *block) }),
                None => _ = self.map.remove(&at),
            }
        }
        Ok(true)
    }

    /// `p` 这一格现在是不是只由渲染器画的方块。
    fn stands(&mut self, p: IVec3, yes: bool) {
        let col = (p.x >> 4, p.z >> 4);
        if yes {
            let list = self.bare.entry(col).or_default();
            if !list.contains(&p) {
                list.push(p);
            }
        } else if let Some(list) = self.bare.get_mut(&col) {
            list.retain(|q| *q != p);
        }
    }

    /// 自己刚放下、服务端还没说的（原版客户端放下时就建好方块实体）：先照手里那件画，服务端发来的会换掉它，
    /// 不认的话方块换回去，这一份就对不上、不画了。
    pub fn foresee(&mut self, list: impl IntoIterator<Item = (IVec3, BlockEntity)>, block_at: impl Fn(IVec3) -> BlockId) {
        for (p, data) in list {
            let block = block_at(p);
            // 已经有的是服务端说的：点它一下也会在预测里建一份空的
            if sim::block_entity::renders_block(block) && self.get(p).is_none() {
                self.map.insert(p, Held { block, data: Arc::new(data), fits: true });
                self.mark(vec![p]);
            }
        }
    }

    /// 方块改了：再看一遍那几格对不对得上。
    pub fn changed(&mut self, changes: &[Change], chunks: &impl Columns) {
        for change in changes {
            let blocks = match change {
                Change::Blocks { blocks, .. } => blocks,
                // 自己生成的列到得比它的方块实体晚（openspec 变更 gen-delta）
                Change::Load(c, column) => {
                    let bare = drawn_by_renderer(*c, column);
                    if bare.is_empty() { self.bare.remove(c) } else { self.bare.insert(*c, bare) };
                    for (p, h) in self.map.iter_mut().filter(|(p, _)| (p.x >> 4, p.z >> 4) == *c) {
                        h.fits = fits(chunks, *p, h.block);
                    }
                    continue;
                }
                Change::Unload(c) => {
                    self.bare.remove(c);
                    continue;
                }
            };
            for (p, id) in blocks {
                let p = IVec3::from(*p);
                self.stands(p, sim::block_entity::renders_block(*id));
                if let Some(h) = self.map.get_mut(&p) {
                    h.fits = fits(chunks, p, h.block);
                    self.mark(vec![p]);
                }
            }
        }
    }
}
