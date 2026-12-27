//! 没有这份地形的玩家要粗的地面和颜色，一块一块地给（openspec 变更 remote-sketch，design.md D3、D4）。
//! 一块怎么做在 `world::sketch`，客户端的那一半在 `client/src/far.rs`。

use protocol::ConnectionHandle;
use protocol::game::chunk::{ChunkBody, ClientboundLevelSketch};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use world::chunks::ChunkStore;
use world::fast::Set;
use world::sketch::{COARSEST, Edited as EditedColumn, FINEST, MAX_EDITED, Piece, make};
use world::wire::{SKETCH_SEND, View, encode_sketch};

use super::far::Edited;

type Col = (i32, i32);

/// 排着队的最多几块；再多的不理，客户端过一会儿会再要。
const MAX_QUEUE: usize = 1024;
/// 离他最远多少个区块。
const MAX_DISTANCE: i64 = 2048;
/// 连接上压着这么多字节就先不发：区块先走。
const MAX_QUEUED: usize = 64 << 10;
/// 改过的隔几刻重发一遍。
const EVERY: u32 = 40;
/// 记多少块给过他。满了从头记：忘掉的以后改了不会补发。
const MAX_GIVEN: usize = 1 << 15;

/// 一个玩家。
#[derive(Default)]
pub struct Seen {
    queue: VecDeque<Piece>,
    queued: Set<Piece>,
    /// 给过他的地面。
    given: Set<Piece>,
    /// 给过他，后来又改了的。
    stale: Set<Piece>,
    wait: u32,
    coding: Option<Receiver<Vec<u8>>>,
}

/// 这一块离他够近。粗的块比这个范围还大，看最近的一角。
fn near(p: &Piece, view: View) -> bool {
    let size = p.size() as i64;
    let away = |at: i32, center: i32| {
        let (a, c) = (at as i64 * size, center as i64 * 16);
        (a - c).max(c - (a + size)).max(0)
    };
    away(p.x, view.center.0).max(away(p.z, view.center.1)) <= MAX_DISTANCE * 16
}

/// 这一块里改过、取样取得到的列；太多时只要离中间近的。
fn edited(store: &ChunkStore, p: &Piece) -> Vec<EditedColumn> {
    if p.tint {
        return Vec::new();
    }
    let ([x0, z0], n) = (p.origin(), p.size() / 16);
    let (cx, cz) = (x0 >> 4, z0 >> 4);
    let mut list: Vec<Col> = if (n as usize).pow(2) <= store.edits().len() {
        (0..n * n).map(|i| (cx + i % n, cz + i / n)).filter(|c| store.edits().contains_key(c)).collect()
    } else {
        store.edits().keys().copied().filter(|c| (cx..cx + n).contains(&c.0) && (cz..cz + n).contains(&c.1)).collect()
    };
    list.retain(|&c| Piece::samples(p.log, c));
    if list.len() > MAX_EDITED {
        let away = |c: &Col| ((c.0 - cx - n / 2) as i64).pow(2) + ((c.1 - cz - n / 2) as i64).pow(2);
        list.sort_unstable_by_key(|c| (away(c), *c));
        list.truncate(MAX_EDITED);
    }
    list.into_iter().map(|c| (c, store.edits()[&c].clone(), store.column(c.0, c.1))).collect()
}

impl Seen {
    /// 他要这几块。
    pub(super) fn ask(&mut self, list: Vec<Piece>) {
        for p in list {
            if self.queue.len() < MAX_QUEUE && self.queued.insert(p) {
                self.queue.push_back(p);
            }
        }
    }

    /// 一刻一次，`view` 是他看得见的。
    pub(super) fn tick(&mut self, to: &ConnectionHandle, store: &ChunkStore, view: View) {
        if let Some(rx) = self.coding.take() {
            match rx.try_recv() {
                Ok(bytes) => _ = to.send(ClientboundLevelSketch { body: ChunkBody::received(bytes.into()) }),
                Err(TryRecvError::Empty) => self.coding = Some(rx),
                Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        self.wait = self.wait.saturating_sub(1);
        if self.wait == 0 && !self.stale.is_empty() {
            self.wait = EVERY;
            for p in self.stale.drain() {
                if self.queued.insert(p) {
                    self.queue.push_front(p);
                }
            }
        }
        if self.queue.is_empty() || to.queued_bytes() > MAX_QUEUED {
            return;
        }
        let mut batch = Vec::new();
        while batch.len() < SKETCH_SEND {
            let Some(p) = self.queue.pop_front() else { break };
            self.queued.remove(&p);
            if near(&p, view) {
                batch.push((p, edited(store, &p)));
            }
        }
        if batch.is_empty() {
            return;
        }
        if self.given.len() > MAX_GIVEN {
            self.given.clear();
        }
        self.given.extend(batch.iter().map(|b| b.0).filter(|p| !p.tint));
        let (tx, rx) = channel();
        self.coding = Some(rx);
        let terrain = store.terrain().clone();
        store.pools().background.spawn(move || {
            // 地形的数据没下到的不发：他过一会儿会再要
            let made: Vec<_> = batch.into_iter().filter_map(|(p, edits)| Some((p, make(&terrain, p, &edits)?))).collect();
            let _ = tx.send(encode_sketch(&made));
        });
    }

    /// 这一次改了的列：给过他的要重发。
    pub(super) fn changed(&mut self, edited: &Edited) {
        if self.given.is_empty() {
            return;
        }
        for c in edited.now() {
            for p in (FINEST..=COARSEST).filter(|&log| Piece::samples(log, c)).map(|log| Piece::of(log, c)) {
                if self.given.contains(&p) {
                    self.stale.insert(p);
                }
            }
        }
    }
}
