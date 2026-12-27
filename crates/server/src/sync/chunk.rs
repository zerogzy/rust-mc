//! 区块和方块改动发给网络上的玩家（openspec 变更 chunk-sync，design.md D1～D4、D6）。
//! 编解、发送的快慢在 `world::wire`，客户端的那一半在 `client/src/replica/chunk.rs`。

use crate::ServerPlayer;
use crate::world::recipe::Offer;
use levelgen::ChunkBiomes;
use protocol::ConnectionHandle;
use protocol::game::block::{ClientboundBlockUpdate, ClientboundSectionBlocksUpdate};
use protocol::game::chunk::*;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender as Tx, channel};
use world::BlockId;
use world::chunks::{Change, ChunkStore};
use world::fast::{Map, Set};
use world::wire::{Changes, Names, Outgoing, Sender, Update, View, encode};

type Col = (i32, i32);
type Cells = Map<[i32; 3], BlockId>;

/// 编好以后又改了这么多格，下次有人等着时就重编。
const MAX_CHANGED: usize = 512;

/// 一个玩家那边有哪些列。
#[derive(Default)]
pub struct Seen {
    /// 开头那一次发过了：网络上的是名字表，同进程的是现在有的全部列。
    named: bool,
    view: Option<View>,
    pub sender: Sender,
    /// 他手里哪些列的方块实体已经给过（[`super::block_entity`]）。他那边列没了，方块实体也跟着没。
    pub(super) entities: Set<Col>,
    /// 同进程的、只给他自己周围的时，他手里有哪些列；None = 加载着的都给他。
    held: Option<Set<Col>>,
    /// 种子发过了（openspec 变更 gen-handshake）。
    offered: bool,
    /// 他说地形建好了，自己能算。
    pub generates: bool,
}

impl Seen {
    /// 单人：这一列递过了。
    pub(super) fn local(&self, c: Col) -> bool {
        self.named && self.held.as_ref().is_none_or(|h| h.contains(&c))
    }

    /// 世界里还有别人（局域网来客）：别人周围的列不给他（openspec 变更 lan-guests）。`list` 是要递给他的，
    /// `near` = 他周围，None 是又只剩他一个，把差的补上。
    fn limit(&mut self, store: &ChunkStore, near: Option<View>, list: &mut Vec<Change>) {
        if near.is_none() && self.held.is_none() {
            return;
        }
        let wants = |c: Col| near.is_none_or(|v| v.contains(c));
        // 以前全给他的，这一次照旧全给，下面再拿掉多的
        let mut held = match self.held.take() {
            None => store.columns().map(|(c, _)| c).collect(),
            Some(mut held) => {
                list.retain_mut(|change| match change {
                    Change::Load(c, _) if wants(*c) => {
                        held.insert(*c);
                        true
                    }
                    Change::Load(c, _) | Change::Unload(c) => {
                        let c = *c;
                        *change = Change::Unload(c);
                        held.remove(&c)
                    }
                    Change::Blocks { cols, blocks, .. } => {
                        cols.retain(|(c, _)| held.contains(c));
                        blocks.retain(|(p, _)| held.contains(&(p[0] >> 4, p[2] >> 4)));
                        !cols.is_empty() || !blocks.is_empty()
                    }
                });
                held
            }
        };
        if near != self.view {
            self.view = near;
            held.retain(|&c| {
                if !wants(c) {
                    list.push(Change::Unload(c));
                }
                wants(c)
            });
            for (c, col) in store.columns() {
                if wants(c) && held.insert(c) {
                    list.push(Change::Load(c, col.clone()));
                }
            }
        }
        self.held = near.is_some().then_some(held);
    }

    /// 他手里有的、等着发的一共几列还没发完。
    pub fn pending(&self) -> usize {
        self.sender.pending()
    }

    /// 他看多远，单位是区块；还没给他发过区块的是 None。
    pub(super) fn radius(&self) -> Option<i32> {
        self.view.map(|v| v.radius)
    }

    fn look(&mut self, to: &ConnectionHandle, view: Option<View>) {
        if view == self.view {
            return;
        }
        if let Some(v) = view {
            if self.view.map(|o| o.center) != Some(v.center) {
                let _ = to.send(ClientboundSetChunkCacheCenter { x: v.center.0, z: v.center.1 });
            }
            if self.view.map(|o| o.radius) != Some(v.radius) {
                let _ = to.send(ClientboundSetChunkCacheRadius { radius: v.radius });
            }
        }
        let (new, old) = View::difference(self.view, view);
        self.view = view;
        old.into_iter().for_each(|c| self.leave(to, c));
        new.into_iter().for_each(|c| self.sender.enter(c));
    }

    fn leave(&mut self, to: &ConnectionHandle, c: Col) {
        self.entities.remove(&c);
        if self.sender.leave(c) {
            let _ = to.send(ClientboundForgetLevelChunk { pos: [c.0, c.1] });
        }
    }

    fn update(&mut self, to: &ConnectionHandle, u: &Update) {
        self.sender.updated(u.len());
        let _ = match u {
            Update::Block { pos, state } => to.send(ClientboundBlockUpdate { pos: *pos, block_state: *state }),
            Update::Section { section, cells } => {
                let (positions, states) = cells.iter().copied().unzip();
                to.send(ClientboundSectionBlocksUpdate { section_pos: *section, positions, states })
            }
        };
    }

    fn batch(&mut self, to: &ConnectionHandle, chunks: &Chunks) {
        let empty = self.sender.mark_due();
        if empty {
            let _ = to.send(ClientboundChunkBatchStart { seq: self.sender.seq() });
            let _ = to.send(ClientboundChunkBatchFinished { batch_size: 0 });
        }
        let Some(view) = self.view else { return };
        let batch = self.sender.next(view.center, to.queued_bytes(), |c| chunks.body(c).is_some());
        if batch.is_empty() {
            return;
        }
        let _ = to.send(ClientboundChunkBatchStart { seq: self.sender.seq() });
        let mut later = Changes::default();
        for &c in &batch {
            let Some(e) = chunks.cols.get(&c) else { continue };
            let Some(body) = &e.body else { continue };
            let _ = to.send(ClientboundLevelChunk { x: c.0, z: c.1, body: body.clone() });
            later.add(&e.changed.iter().map(|(p, id)| (*p, *id)).collect::<Vec<_>>());
        }
        let _ = to.send(ClientboundChunkBatchFinished { batch_size: batch.len() as i32 });
        later.take().iter().for_each(|u| self.update(to, u));
    }
}

/// 一列编好的样子。
#[derive(Default)]
struct Encoded {
    body: Option<ChunkBody>,
    /// `body` 开始编以后改过的格子。
    changed: Cells,
    /// 正在编的那一次：第几次，从那时起改过的格子。
    coding: Option<(u64, Cells)>,
}

/// 编好的列，所有玩家共用。
pub struct Chunks {
    names: Option<(ClientboundLevelNames, Arc<Outgoing>)>,
    cols: Map<Col, Encoded>,
    /// 上次看到群系改过几次，和那时改过的列。
    biome_version: u32,
    biomes: Map<Col, Arc<ChunkBiomes>>,
    serial: u64,
    inflight: usize,
    /// 编过几列。
    pub encoded: u64,
    /// 这一次给网络上的人发下一批列。限速按一刻一批算，一刻里调几次的（单人每帧调）只有一次是真。
    pub due: bool,
    /// 网络上的玩家每人发一次的种子；None = 不给。
    pub offer: Option<Offer>,
    tx: Tx<(Col, u64, Vec<u8>)>,
    rx: Receiver<(Col, u64, Vec<u8>)>,
}

impl Default for Chunks {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            names: None,
            cols: Default::default(),
            biome_version: 0,
            biomes: Default::default(),
            serial: 0,
            inflight: 0,
            encoded: 0,
            due: true,
            offer: None,
            tx,
            rx,
        }
    }
}

impl Chunks {
    fn body(&self, c: Col) -> Option<&ChunkBody> {
        self.cols.get(&c)?.body.as_ref()
    }

    /// 一刻一次。`views` 和 `players` 一一对应。
    pub fn send(&mut self, store: &mut ChunkStore, players: &mut [ServerPlayer], views: &[Option<View>]) {
        profile::zone!("send_chunks");
        self.collect();
        let mut updates = Changes::default();
        let (mut gone, mut again) = (Vec::new(), Vec::new());
        let changes = std::mem::take(&mut store.out);
        self.send_local(store, players, views, &changes);
        for change in changes {
            match change {
                Change::Load(c, _) => {
                    self.cols.remove(&c);
                    again.push(c);
                }
                Change::Unload(c) => {
                    self.cols.remove(&c);
                    gone.push(c);
                }
                Change::Blocks { blocks, .. } => {
                    for &(p, id) in &blocks {
                        let Some(e) = self.cols.get_mut(&(p[0] >> 4, p[2] >> 4)) else { continue };
                        e.changed.insert(p, id);
                        if let Some((_, since)) = &mut e.coding {
                            since.insert(p, id);
                        }
                    }
                    updates.add(&blocks);
                }
            }
        }
        for c in self.edited_biomes(store) {
            self.cols.remove(&c);
            again.push(c);
        }
        let updates = updates.take();

        let mut waiting = Vec::new();
        for (p, view) in players.iter_mut().zip(views).filter(|(p, _)| !p.connection.is_memory_connection()) {
            let (seen, to) = (&mut p.seen.chunk, &p.connection);
            if view.is_some() && !seen.named {
                seen.named = true;
                let _ = to.send(self.names(store).0.clone());
            }
            if view.is_some()
                && !seen.offered
                && let Some(offer) = self.offer.as_mut().and_then(Offer::get)
            {
                seen.offered = true;
                let _ = to.send_any(offer);
            }
            seen.look(to, *view);
            for &c in &gone {
                seen.leave(to, c);
                if view.is_some_and(|v| v.contains(c)) {
                    seen.sender.enter(c);
                }
            }
            again.iter().for_each(|&c| seen.sender.resend(c));
            for u in &updates {
                if seen.sender.sent(u.column()) {
                    seen.update(to, u);
                }
            }
            if self.due {
                seen.batch(to, self);
            }
            if let Some(v) = view {
                waiting.push(seen.sender.waiting(v.center));
            }
        }
        self.encode(store, &waiting);
    }

    /// 同一个进程里的玩家：变化原样递过去，不编码、不限速（openspec 变更 chunk-replica D1）。
    /// 视野半径是 0 的给加载着的全部列。
    fn send_local(&self, store: &ChunkStore, players: &mut [ServerPlayer], views: &[Option<View>], changes: &[Change]) {
        for (p, view) in players.iter_mut().zip(views).filter(|(p, _)| p.connection.is_memory_connection()) {
            let Some(view) = view else { continue };
            // 第一次递现在有的全部列：之前的变化可能让别人取走了
            let mut list: Vec<Change> = if std::mem::replace(&mut p.seen.chunk.named, true) {
                changes.to_vec()
            } else {
                store.columns().map(|(c, col)| Change::Load(c, col.clone())).collect()
            };
            p.seen.chunk.limit(store, Some(*view).filter(|v| v.radius > 0), &mut list);
            for change in &list {
                if let Change::Unload(c) = change {
                    p.seen.chunk.entities.remove(c);
                }
            }
            if !list.is_empty() {
                let _ = p.connection.send(ClientboundLevelChanges { changes: ChunkBody::local(Arc::new(list), |_| Vec::new()) });
            }
        }
    }

    fn names(&mut self, store: &ChunkStore) -> &(ClientboundLevelNames, Arc<Outgoing>) {
        self.names.get_or_insert_with(|| {
            let names = Names::local(store.terrain().biome_data().map(|b| &**b));
            let h = store.height();
            (ClientboundLevelNames { min_y: h.min_y(), height: h.height(), names: names.pack().into() }, Arc::new(Outgoing::new(&names)))
        })
    }

    /// 收编好的。
    fn collect(&mut self) {
        while let Ok((c, serial, bytes)) = self.rx.try_recv() {
            self.inflight -= 1;
            self.encoded += 1;
            // 编的时候卸了、换了：不要
            let Some(e) = self.cols.get_mut(&c) else { continue };
            if let Some((_, since)) = e.coding.take_if(|(s, _)| *s == serial) {
                (e.body, e.changed) = (Some(ChunkBody::received(bytes.into())), since);
            }
        }
    }

    /// 编玩家等着的列：几个玩家轮着来，各自由近到远。
    fn encode(&mut self, store: &ChunkStore, waiting: &[Vec<Col>]) {
        let limit = store.pools().fast_threads * 4;
        let longest = waiting.iter().map(Vec::len).max().unwrap_or(0);
        for c in (0..longest).flat_map(|i| waiting.iter().filter_map(move |w| w.get(i).copied())) {
            if self.inflight >= limit {
                return;
            }
            if self.cols.get(&c).is_some_and(|e| e.coding.is_some() || e.body.is_some() && e.changed.len() <= MAX_CHANGED) {
                continue;
            }
            let Some(col) = store.column(c.0, c.1) else { continue };
            let names = self.names(store).1.clone();
            self.serial += 1;
            self.inflight += 1;
            let (serial, tx, terrain) = (self.serial, self.tx.clone(), store.terrain().clone());
            self.cols.entry(c).or_default().coding = Some((serial, Cells::default()));
            store.pools().fast.spawn(move || {
                let _ = tx.send((c, serial, encode(&terrain, c, &col, &names)));
            });
        }
    }

    /// 从上次以来命令改过群系的列。
    fn edited_biomes(&mut self, store: &ChunkStore) -> Vec<Col> {
        let version = store.terrain().biome_version();
        if version == self.biome_version {
            return Vec::new();
        }
        self.biome_version = version;
        let Some(edited) = store.terrain().edited_biomes() else { return Vec::new() };
        let mut out = Vec::new();
        for c in edited.chunks() {
            let Some(b) = edited.get(c) else { continue };
            if !self.biomes.get(&c).is_some_and(|old| Arc::ptr_eq(old, &b)) {
                self.biomes.insert(c, b);
                out.push(c);
            }
        }
        out
    }
}
