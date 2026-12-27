//! 玩家没看见的地方被改过哪里，慢慢补发给他：他自己有地形，差的只是改动（openspec 变更 remote-far，design.md D4）。
//! 编解在 `world::wire`，客户端的那一半在 `client/src/far.rs`。

use protocol::ConnectionHandle;
use protocol::game::chunk::{ChunkBody, ClientboundLevelFarEdits};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use world::chunks::ChunkStore;
use world::fast::{Map, Set};
use world::wire::{FAR_CELLS, FAR_COLUMNS, FAR_ENOUGH, View, encode_far};

type Col = (i32, i32);

/// 隔几刻挑一遍。
const EVERY: u32 = 40;
/// 最远多少个区块。
const MAX_DISTANCE: i32 = 1 << 14;
/// 连接上压着这么多字节就先不发：区块先走。
const MAX_QUEUED: usize = 64 << 10;

/// 每一列改过几次，所有玩家共用。
#[derive(Default)]
pub struct Edited {
    /// 从开始记起改过几次；没有的是 0。
    revisions: Map<Col, u64>,
    /// 这一次改了的。
    now: Set<Col>,
    /// 这一次加载、以前没见过改动的：第一次生成时放的结构也记成改动，这时才有。
    fresh: Vec<Col>,
    /// 加载过、有改动的。
    met: Set<Col>,
}

impl Edited {
    pub(super) fn begin(&mut self) {
        self.now.clear();
        self.fresh.clear();
    }

    /// 加载了一列有改动的。
    pub(super) fn loaded(&mut self, c: Col) {
        if self.met.insert(c) {
            self.fresh.push(c);
        }
    }

    /// 这一次和以前不一样了的列。
    pub(super) fn now(&self) -> impl Iterator<Item = Col> + '_ {
        self.now.iter().chain(&self.fresh).copied()
    }

    pub(super) fn changed(&mut self, c: Col) {
        if self.now.insert(c) {
            *self.revisions.entry(c).or_default() += 1;
        }
    }

    fn revision(&self, c: Col) -> u64 {
        self.revisions.get(&c).copied().unwrap_or(0)
    }
}

/// 一个玩家知道哪些。
#[derive(Default)]
pub struct Seen {
    /// 他要画到多远，区块数；0 = 没说过，什么也不给。
    distance: i32,
    /// 他知道的是第几次改动以后的样子。
    known: Map<Col, u64>,
    /// 刚离开他视野的。
    left: Vec<Col>,
    /// 等着发的，近的在末尾。
    queue: Vec<Col>,
    /// 再过几刻挑一遍。
    wait: u32,
    /// 正在编的：里面有哪几列、各是第几次改动以后的。
    coding: Option<(Vec<(Col, u64)>, Receiver<Vec<u8>>)>,
}

impl Seen {
    pub(super) fn look(&mut self, distance: i32) {
        self.distance = distance.clamp(0, MAX_DISTANCE);
        // 近处的已经知道了，只是范围变了
        self.queue.clear();
        self.wait = self.wait.min(EVERY / 8);
    }

    /// 他手里的这一列撤了。
    pub(super) fn leave(&mut self, c: Col) {
        if self.distance > 0 {
            self.left.push(c);
        }
    }

    /// 撤了的列他手里是最新的，除非就是这一次改的：那几格没有发给他。
    pub(super) fn remember(&mut self, edited: &Edited, store: &ChunkStore) {
        for c in self.left.drain(..) {
            if !edited.now.contains(&c) && store.edits().contains_key(&c) {
                self.known.insert(c, edited.revision(c));
            }
        }
    }

    /// 他还不知道这一列现在的样子。
    fn missing(&self, c: Col, unchanged: bool, edited: &Edited) -> bool {
        self.known.get(&c).map_or(!unchanged, |&r| r != edited.revision(c))
    }

    /// 一刻一次，`view` 是他看得见的。
    pub(super) fn tick(&mut self, to: &ConnectionHandle, edited: &Edited, store: &ChunkStore, view: View) {
        if self.distance == 0 {
            return;
        }
        self.wait = self.wait.saturating_sub(1);
        if let Some((list, rx)) = self.coding.take() {
            match rx.try_recv() {
                Ok(bytes) => {
                    let _ = to.send(ClientboundLevelFarEdits { body: ChunkBody::received(bytes.into()) });
                    // 编的时候他走近看过又走了，手里的比这一份新：这一份会盖掉它，要再发
                    for (c, r) in list {
                        if self.known.get(&c) != Some(&r) {
                            self.known.remove(&c);
                        }
                    }
                }
                Err(TryRecvError::Empty) => self.coding = Some((list, rx)),
                Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        if self.queue.is_empty() {
            if self.wait > 0 {
                return;
            }
            self.wait = EVERY;
            self.choose(edited, store, view);
        }
        if self.queue.is_empty() || to.queued_bytes() > MAX_QUEUED {
            return;
        }
        let (mut batch, mut cells) = (Vec::new(), 0);
        while batch.len() < FAR_COLUMNS && cells < FAR_ENOUGH {
            let Some(c) = self.queue.pop() else { break };
            let Some(edits) = store.edits().get(&c) else { continue };
            // 排着的时候走近了，或者已经知道了
            if view.contains(c) || !self.missing(c, edits.is_empty(), edited) {
                continue;
            }
            self.known.insert(c, edited.revision(c));
            if edits.len() <= FAR_CELLS {
                cells += edits.len();
                batch.push((c, edits.clone()));
            }
        }
        if !batch.is_empty() {
            let (tx, rx) = channel();
            self.coding = Some((batch.iter().map(|(c, _)| (*c, edited.revision(*c))).collect(), rx));
            store.pools().background.spawn(move || _ = tx.send(encode_far(&batch)));
        }
    }

    /// 挑出范围以内、不在他手里、还不知道的。
    fn choose(&mut self, edited: &Edited, store: &ChunkStore, view: View) {
        profile::zone!("far_choose");
        let far = |c: Col| (c.0 as i64 - view.center.0 as i64).pow(2) + (c.1 as i64 - view.center.1 as i64).pow(2);
        let reach = (self.distance as i64).pow(2);
        let mut queue: Vec<(i64, Col)> = store
            .edits()
            .iter()
            .map(|(&c, edits)| (far(c), c, edits))
            .filter(|&(d, c, edits)| d <= reach && !view.contains(c) && self.missing(c, edits.is_empty(), edited))
            .map(|(d, c, _)| (d, c))
            .collect();
        queue.sort_unstable_by(|a, b| b.cmp(a));
        self.queue = queue.into_iter().map(|(_, c)| c).collect();
    }
}
