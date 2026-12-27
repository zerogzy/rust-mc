//! 客户端手里的区块：只由包得出，出来的变化直接喂给网格和光照（openspec 变更 chunk-sync，design.md D5）。
//! 服务端的那一半在 `server/src/sync/chunk.rs`。

use protocol::Received;
use crate::predict::pending::Pending;
use glam::DVec3;
use protocol::game::block::{ClientboundBlockChangedAck, ClientboundBlockUpdate, ClientboundSectionBlocksUpdate};
use protocol::game::chunk::*;
use std::sync::Arc;
use std::time::Instant;
use world::chunks::{Change, Columns};
use world::climate::Climate;
use world::fast::Map;
use world::wire::{BatchPace, Inbox, Incoming, Names, Update, WireError, decode};
use world::{BlockId, Column, LevelHeight};

/// 区块坐标最大多少：乘 16 不溢出。
const MAX_CHUNK: u32 = 1 << 26;
/// 名字表来之前最多存几条改动。
const MAX_EARLY: usize = 1 << 16;

type Col = (i32, i32);

pub struct Chunks {
    /// 名字表来了才有。
    names: Option<(LevelHeight, Incoming)>,
    /// 比名字表先到的改动，方块还是服务器的编号。
    early: Vec<Update>,
    inbox: Inbox,
    pace: BatchPace,
    clock: Instant,
    /// 气候是 None 的：单人的，用时问本机的地形。
    cols: Map<Col, (Arc<Column>, Option<Climate>)>,
    /// 改过的、还没放进 [`Self::out`] 的格子。
    edited: Vec<([i32; 3], BlockId)>,
    /// 自己先改了、服务器还没确认的格子（openspec 变更 prediction-blocks）。
    pub pending: Pending,
    rev: u64,
    /// 同进程的服务端改到第几次了；网络上的没有。
    theirs: Option<u64>,
    /// 同进程的世界多高（[`Self::beside`]）。
    given: Option<LevelHeight>,
    /// 服务器说的中心和半径。
    pub center: Col,
    pub radius: i32,
    /// 发生了什么，和 `ChunkStore::out` 一样；网格和光照取走。
    pub out: Vec<Change>,
    /// 要回给服务器的。
    pub replies: Vec<ServerboundChunkBatchReceived>,
    /// 服务器发的不对，要断开：原因。
    pub fault: Option<String>,
}

impl Default for Chunks {
    fn default() -> Self {
        Self {
            names: None,
            early: Vec::new(),
            inbox: Inbox::default(),
            pace: BatchPace::default(),
            clock: Instant::now(),
            cols: Default::default(),
            edited: Vec::new(),
            pending: Pending::default(),
            rev: 0,
            theirs: None,
            given: None,
            center: (0, 0),
            radius: 0,
            out: Vec::new(),
            replies: Vec::new(),
            fault: None,
        }
    }
}

impl Columns for Chunks {
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.cols.get(&(cx, cz)).map(|c| c.0.clone())
    }
}

impl Chunks {
    /// 服务端在同一个进程的另一条线程上（openspec 变更 server-thread）：列原样递过来，没有名字表，高度从地形知道。
    pub fn beside(height: LevelHeight) -> Self {
        Self { given: Some(height), theirs: Some(0), ..Default::default() }
    }

    /// 有哪些列。
    pub fn columns(&self) -> impl Iterator<Item = Col> + '_ {
        self.cols.keys().copied()
    }

    /// 世界从哪一层到哪一层；名字表来了才知道。
    pub fn height(&self) -> Option<LevelHeight> {
        self.names.as_ref().map(|n| n.0).or(self.given)
    }

    /// 服务器随整列发来的气候。单人的不带。
    pub fn climate(&self, cx: i32, cz: i32) -> Option<Climate> {
        self.cols.get(&(cx, cz))?.1
    }

    /// 重新进游戏：从头来，手里的都卸掉。
    pub fn reset(&mut self) {
        self.flush();
        let mut out = std::mem::take(&mut self.out);
        out.extend(self.cols.keys().map(|&c| Change::Unload(c)));
        *self = Self { out, rev: self.rev, theirs: self.theirs, given: self.given, pending: self.pending.renewed(), ..Default::default() };
    }

    /// 这一格是什么；没有这一列是空气。
    pub fn block(&self, [x, y, z]: [i32; 3]) -> BlockId {
        match self.cols.get(&(x >> 4, z >> 4)) {
            Some((col, _)) => col.get((x & 15) as usize, y, (z & 15) as usize),
            None => world::AIR,
        }
    }

    /// 改手里的一格，返回原来是什么；没有这一列、没变的是 None。
    fn set(&mut self, p @ [x, y, z]: [i32; 3], id: BlockId) -> Option<BlockId> {
        if self.height().is_some_and(|h| h.index(y >> 4).is_none()) {
            return None;
        }
        let (col, _) = self.cols.get_mut(&(x >> 4, z >> 4))?;
        let (x, z) = ((x & 15) as usize, (z & 15) as usize);
        let old = col.get(x, y, z);
        if old == id {
            return None;
        }
        Arc::make_mut(col).set(x, y, z, id);
        self.edited.push((p, id));
        Some(old)
    }

    /// 服务器还不知道的改动：先改手里的，记下原来的（`ClientLevel.setBlock` 在预测当中时）。没在预测时不改。
    pub fn predict(&mut self, p: [i32; 3], id: BlockId) -> bool {
        if !self.pending.predicting() {
            return false;
        }
        let Some(old) = self.set(p, id) else { return false };
        self.pending.retain(p, old);
        true
    }

    /// 序号不超过 `sequence` 的都有结果了：换成服务器说的（`endPredictionsUpTo`）。
    fn acknowledged(&mut self, sequence: i32) {
        for (p, id, from) in self.pending.end_up_to(sequence) {
            if self.set(p, id).is_some() {
                self.pending.corrected.extend(from.map(|from: DVec3| (p, id, from)));
            }
        }
    }

    /// 收一个包；不认的返回 false。
    pub fn packet(&mut self, p: &Received) -> bool {
        let done = if let Some(c) = p.get::<ClientboundLevelChanges>() {
            self.local(c)
        } else if let Some(n) = p.get::<ClientboundLevelNames>() {
            self.named(n)
        } else if let Some(c) = p.get::<ClientboundLevelChunk>() {
            self.load(c)
        } else if let Some(b) = p.get::<ClientboundBlockUpdate>() {
            self.update(Update::Block { pos: b.pos, state: b.block_state })
        } else if let Some(b) = p.get::<ClientboundSectionBlocksUpdate>() {
            self.update(Update::Section { section: b.section_pos, cells: b.positions.iter().copied().zip(b.states.iter().copied()).collect() })
        } else if let Some(a) = p.get::<ClientboundBlockChangedAck>() {
            self.acknowledged(a.sequence);
            Ok(())
        } else if let Some(b) = p.get::<ClientboundChunkBatchStart>() {
            self.pace.start(self.clock.elapsed().as_nanos() as u64);
            self.inbox.batch(b.seq)
        } else if let Some(b) = p.get::<ClientboundChunkBatchFinished>() {
            self.pace.finish(b.batch_size.max(0) as usize, self.clock.elapsed().as_nanos() as u64);
            self.replies.push(ServerboundChunkBatchReceived { desired_chunks_per_tick: self.pace.per_tick() });
            Ok(())
        } else if let Some(f) = p.get::<ClientboundForgetLevelChunk>() {
            self.forget((f.pos[0], f.pos[1]));
            Ok(())
        } else if let Some(c) = p.get::<ClientboundSetChunkCacheCenter>() {
            self.center = (c.x, c.z);
            Ok(())
        } else if let Some(r) = p.get::<ClientboundSetChunkCacheRadius>() {
            self.radius = r.radius;
            Ok(())
        } else {
            return false;
        };
        if let Err(e) = done {
            self.fault.get_or_insert(e.0);
        }
        true
    }

    /// 单人：服务端在同一个进程里，变化原样递过来（openspec 变更 chunk-replica D1）。
    fn local(&mut self, c: &ClientboundLevelChanges) -> Result<(), WireError> {
        let Some(list) = c.changes.value::<Vec<Change>>() else { return Err(WireError("level_changes 不能走网络".into())) };
        for change in list.iter() {
            let change = if self.pending.is_empty() { change.clone() } else { self.kept(change) };
            match &change {
                Change::Load(at, col) => _ = self.cols.insert(*at, (col.clone(), None)),
                Change::Unload(at) => {
                    self.pending.forget(*at);
                    self.cols.remove(at);
                }
                Change::Blocks { cols, rev, .. } => {
                    self.theirs = self.theirs.map(|_| *rev);
                    for (at, col) in cols {
                        if let Some(c) = self.cols.get_mut(at) {
                            c.0 = col.clone();
                        }
                    }
                }
            }
            self.out.push(change);
        }
        Ok(())
    }

    /// 自己改过、还没确认的格子：记下服务端说的，画面上还是自己改的（openspec 变更 server-thread）。
    fn kept(&mut self, change: &Change) -> Change {
        // 先改的先放进去，不然下面整列换掉时会丢
        self.flush();
        let (cols, pending) = (&self.cols, &mut self.pending);
        let mut keep = |at: Col, col: &Arc<Column>| {
            let mut col = col.clone();
            for ([x, y, z], known) in pending.of_column(at) {
                let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
                *known = col.get(lx, y, lz);
                if let Some((mine, _)) = cols.get(&at)
                    && mine.get(lx, y, lz) != *known
                {
                    Arc::make_mut(&mut col).set(lx, y, lz, mine.get(lx, y, lz));
                }
            }
            col
        };
        match change {
            Change::Load(at, col) => Change::Load(*at, keep(*at, col)),
            Change::Unload(at) => Change::Unload(*at),
            Change::Blocks { rev, cols, blocks } => {
                let cols: Vec<_> = cols.iter().map(|(at, col)| (*at, keep(*at, col))).collect();
                let now = |&([x, y, z], id): &([i32; 3], BlockId)| {
                    let col = cols.iter().find(|c| c.0 == (x >> 4, z >> 4));
                    ([x, y, z], col.map_or(id, |c| c.1.get((x & 15) as usize, y, (z & 15) as usize)))
                };
                let blocks = blocks.iter().map(now).collect();
                Change::Blocks { rev: *rev, cols, blocks }
            }
        }
    }

    fn named(&mut self, n: &ClientboundLevelNames) -> Result<(), WireError> {
        if self.names.is_some() {
            return Err(WireError("名字表发了两次".into()));
        }
        let height = LevelHeight::new(n.min_y, n.height).map_err(WireError)?;
        self.names = Some((height, Incoming::new(&Names::unpack(&n.names)?)?));
        std::mem::take(&mut self.early).into_iter().try_for_each(|u| self.update(u))
    }

    fn load(&mut self, c: &ClientboundLevelChunk) -> Result<(), WireError> {
        let at = (c.x, c.z);
        let Some((height, names)) = &self.names else { return Err(WireError("没有名字表就来了区块".into())) };
        near(at)?;
        let (mut col, climate) = decode(c.body.bytes(), at, *height, names)?;
        self.inbox.column(at, &mut col);
        // 没确认的格子：记下新的，画面上还是自己改的
        for (p @ [x, y, z], known) in self.pending.of_column(at) {
            let (x, z) = ((x & 15) as usize, (z & 15) as usize);
            *known = col.get(x, y, z);
            if let Some((old, _)) = self.cols.get(&at) {
                col.set(p[0] as usize & 15, y, z, old.get(x, y, z));
            }
        }
        self.flush();
        let col = Arc::new(col);
        self.out.push(Change::Load(at, col.clone()));
        if let Some((old, _)) = self.cols.insert(at, (col.clone(), Some(climate))) {
            self.edited = differences(at, &old, &col);
            self.flush();
        }
        Ok(())
    }

    fn update(&mut self, u: Update) -> Result<(), WireError> {
        let Some((height, names)) = &self.names else {
            self.early.push(u);
            return if self.early.len() > MAX_EARLY { Err(WireError("一直没有名字表".into())) } else { Ok(()) };
        };
        let (at, y) = match &u {
            Update::Block { pos, .. } => (u.column(), pos[1] >> 4),
            Update::Section { section, .. } => (u.column(), section[1]),
        };
        near(at)?;
        // 先比大小：太大的数在 index 里会溢出
        if y.unsigned_abs() > 1 << 12 || height.index(y).is_none() {
            return Err(WireError(format!("改动在世界外面：第 {y} 段")));
        }
        let u = match u {
            Update::Block { pos, state } => Update::Block { pos, state: names.block(state)? },
            Update::Section { section, cells } => {
                Update::Section { section, cells: cells.into_iter().map(|(p, id)| Ok((p, names.block(id)?))).collect::<Result<_, WireError>>()? }
            }
        };
        let blocks = self.inbox.update(&u)?;
        for (p, id) in blocks {
            // 自己改过、还没确认的只记下来
            if !self.pending.update(p, id) {
                self.set(p, id);
            }
        }
        Ok(())
    }

    fn forget(&mut self, at: Col) {
        self.inbox.forget(at);
        self.pending.forget(at);
        self.flush();
        if self.cols.remove(&at).is_some() {
            self.out.push(Change::Unload(at));
        }
    }

    /// 收完一轮包：攒着的改动并成一条放进 [`Self::out`]。
    pub fn flush(&mut self) {
        if self.edited.is_empty() {
            return;
        }
        let blocks = std::mem::take(&mut self.edited);
        let mut cols: Vec<(Col, Arc<Column>)> = Vec::new();
        for ([x, _, z], _) in &blocks {
            let at = (x >> 4, z >> 4);
            if !cols.iter().any(|c| c.0 == at)
                && let Some(c) = self.cols.get(&at)
            {
                cols.push((at, c.0.clone()));
            }
        }
        // 光照由同进程的服务端给时，网格等的是它办完这次改动以后的那一份，编号接在它的后面
        let rev = self.theirs.map(|r| r + 1).unwrap_or_else(|| {
            self.rev += 1;
            self.rev
        });
        self.out.push(Change::Blocks { rev, cols, blocks });
    }
}

fn near((x, z): Col) -> Result<(), WireError> {
    if x.unsigned_abs().max(z.unsigned_abs()) > MAX_CHUNK { Err(WireError(format!("区块 {x} {z} 太远"))) } else { Ok(()) }
}

/// 换了一份列，哪些格子和原来的不同。
fn differences((cx, cz): Col, old: &Column, new: &Column) -> Vec<([i32; 3], BlockId)> {
    let mut out = Vec::new();
    for s in (0..new.height.sections()).filter(|&s| old.sections[s].is_some() || new.sections[s].is_some()) {
        let y0 = new.height.section_y(s) * 16;
        for (y, z, x) in (y0..y0 + 16).flat_map(|y| (0..16).flat_map(move |z| (0..16).map(move |x| (y, z, x)))) {
            let id = new.get(x, y, z);
            if old.get(x, y, z) != id {
                out.push(([cx * 16 + x as i32, y, cz * 16 + z as i32], id));
            }
        }
    }
    out
}
