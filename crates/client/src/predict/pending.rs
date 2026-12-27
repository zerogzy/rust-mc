//! 自己先改了、服务器还没确认的方块。照 `BlockStatePredictionHandler`，副本 `replica::chunk::Chunks` 拿着它。

use glam::DVec3;
use world::BlockId;
use world::fast::Map;

/// 一格：最后是第几次改的，服务器说它是什么，头一次改时玩家在哪。
struct Known {
    sequence: i32,
    block: BlockId,
    player: DVec3,
}

#[derive(Default)]
pub struct Pending {
    known: Map<[i32; 3], Known>,
    sequence: i32,
    /// 正在预测：玩家在哪。
    now: Option<DVec3>,
    /// 最后一次被服务器传送时到了第几次。0 = 没有过。
    teleport: i32,
    /// 服务器确认到第几次。
    confirmed: i32,
    /// 换回来的格子，和改它时玩家在哪：卡住人时要退回去（[`super::blocks::Predictor::settle`]）。
    pub corrected: Vec<([i32; 3], BlockId, DVec3)>,
}

impl Pending {
    /// 重新进游戏：没确认的都不要了，序号接着往上，免得和路上的旧确认撞。
    pub fn renewed(&self) -> Self {
        Self { sequence: self.sequence, teleport: self.sequence, confirmed: self.sequence, ..Default::default() }
    }

    pub fn confirmed(&self) -> i32 {
        self.confirmed
    }

    /// 开始一次预测，返回序号。从现在到 [`Self::stop`]，改的格子都记在它名下。
    pub fn start(&mut self, player: DVec3) -> i32 {
        self.sequence += 1;
        self.now = Some(player);
        self.sequence
    }

    pub fn stop(&mut self) {
        self.now = None;
    }

    pub fn predicting(&self) -> bool {
        self.now.is_some()
    }

    /// 服务器把玩家挪走了：之前的预测不再把他退回原处。
    pub fn teleported(&mut self) {
        self.teleport = self.sequence;
    }

    /// 没确认的这一格，服务器说是什么；没改过、确认了的是 None。
    pub(crate) fn known(&self, p: [i32; 3]) -> Option<BlockId> {
        self.known.get(&p).map(|k| k.block)
    }

    /// 还有几格没确认。
    pub fn len(&self) -> usize {
        self.known.len()
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    /// 改了一格，原来是 `old`。
    pub(crate) fn retain(&mut self, p: [i32; 3], old: BlockId) {
        let Some(player) = self.now else { return };
        let sequence = self.sequence;
        self.known.entry(p).and_modify(|k| k.sequence = sequence).or_insert(Known { sequence, block: old, player });
    }

    /// 服务器说这一格变了。返回 true = 记下了，先别改画面上的。
    pub(crate) fn update(&mut self, p: [i32; 3], id: BlockId) -> bool {
        self.known.get_mut(&p).map(|k| k.block = id).is_some()
    }

    /// 这一列里没确认的格子和服务器说的。
    pub(crate) fn of_column(&mut self, at: (i32, i32)) -> impl Iterator<Item = ([i32; 3], &mut BlockId)> {
        self.known.iter_mut().filter(move |(p, _)| (p[0] >> 4, p[2] >> 4) == at).map(|(p, k)| (*p, &mut k.block))
    }

    pub(crate) fn forget(&mut self, at: (i32, i32)) {
        self.known.retain(|p, _| (p[0] >> 4, p[2] >> 4) != at);
    }

    /// 有结果的格子：服务器说是什么，换回来时玩家能退回哪里。
    pub(crate) fn end_up_to(&mut self, sequence: i32) -> Vec<([i32; 3], BlockId, Option<DVec3>)> {
        let mut out = Vec::new();
        let teleport = self.teleport;
        self.confirmed = self.confirmed.max(sequence);
        self.known.retain(|p, k| {
            let done = k.sequence <= sequence;
            if done {
                out.push((*p, k.block, (teleport < sequence).then_some(k.player)));
            }
            !done
        });
        out
    }
}
