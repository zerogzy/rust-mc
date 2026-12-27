//! 一刻里的方块改动（design.md D7）：服务端按区段攒，客户端分得清一条改动比手里的整列新还是旧。

use super::buf::{WireError, bad};
use crate::fast::Map;
use crate::{BlockId, Column};
use std::collections::BTreeMap;

/// 客户端的账最多记多少格。
const MAX_CELLS: usize = 1 << 20;

/// 发出去的一条改动。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// 一段里只改了一格（`block_update`）。
    Block { pos: [i32; 3], state: BlockId },
    /// 一段里改了几格（`section_blocks_update`）；位置照 `SectionPos.sectionRelativePos`：`x << 8 | z << 4 | y`。
    Section { section: [i32; 3], cells: Vec<(u16, BlockId)> },
}

impl Update {
    /// 在哪一列。
    pub fn column(&self) -> (i32, i32) {
        match self {
            Update::Block { pos: [x, _, z], .. } => (x >> 4, z >> 4),
            Update::Section { section: [x, _, z], .. } => (*x, *z),
        }
    }

    /// 几格。
    pub fn len(&self) -> usize {
        match self {
            Update::Block { .. } => 1,
            Update::Section { cells, .. } => cells.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 改了的每一格：世界坐标和新方块。
    pub fn blocks(&self) -> Vec<([i32; 3], BlockId)> {
        match self {
            Update::Block { pos, state } => vec![(*pos, *state)],
            Update::Section { section: [sx, sy, sz], cells } => cells
                .iter()
                .map(|&(p, id)| {
                    let p = p as i32;
                    ([sx * 16 + (p >> 8 & 15), sy * 16 + (p & 15), sz * 16 + (p >> 4 & 15)], id)
                })
                .collect(),
        }
    }
}

/// 服务端：一刻里改过的格子，按区段攒，同一格只留最后的。
#[derive(Default)]
pub struct Changes(BTreeMap<[i32; 3], BTreeMap<u16, BlockId>>);

impl Changes {
    /// `Change::Blocks` 里的格子。
    pub fn add(&mut self, blocks: &[([i32; 3], BlockId)]) {
        for &([x, y, z], id) in blocks {
            let cell = (x & 15) << 8 | (z & 15) << 4 | y & 15;
            self.0.entry([x >> 4, y >> 4, z >> 4]).or_default().insert(cell as u16, id);
        }
    }

    /// 一刻完了：每段一条，按区段坐标排。
    pub fn take(&mut self) -> Vec<Update> {
        let one = |(section, cells): ([i32; 3], BTreeMap<u16, BlockId>)| {
            let u = Update::Section { section, cells: cells.into_iter().collect() };
            match u.blocks()[..] {
                [(pos, state)] => Update::Block { pos, state },
                _ => u,
            }
        };
        std::mem::take(&mut self.0).into_iter().map(one).collect()
    }
}

/// 客户端的账：上一批整列以后收到的改动，每格只记最后一次的编号和方块，不管那一列在不在手里。
///
/// 整列和改动走两条通道，谁先到不一定。用法：
/// - 收到改动：[`Self::update`]，返回的格子改在手里的列上（没有那一列就不用改）；
/// - 收到一批的开头：[`Self::batch`]；批里的每一列到了：[`Self::column`]，补上比它新的改动；
/// - 收到撤列：[`Self::forget`]。
#[derive(Default)]
pub struct Inbox {
    /// 收到过几条改动。
    count: u64,
    /// 正在收的这一批已经含着前几条改动。
    seq: u64,
    /// 手里的列各含着前几条。
    have: Map<(i32, i32), u64>,
    log: Map<(i32, i32), Map<[i32; 3], (u64, BlockId)>>,
    cells: usize,
}

impl Inbox {
    /// 收到一条改动，返回手里的列要改哪些格子。
    pub fn update(&mut self, u: &Update) -> Result<Vec<([i32; 3], BlockId)>, WireError> {
        self.count += 1;
        let blocks = u.blocks();
        let have = self.have.get(&u.column()).copied();
        // 比最近一批还旧的，以后到的列都已经含着它
        if self.count > self.seq {
            let log = self.log.entry(u.column()).or_default();
            for &(p, id) in &blocks {
                self.cells += log.insert(p, (self.count, id)).is_none() as usize;
            }
            if self.cells > MAX_CELLS {
                return bad(format!("上一批区块以后改了 {} 格", self.cells));
            }
        }
        Ok(if have.is_some_and(|h| self.count > h) { blocks } else { Vec::new() })
    }

    /// 收到一批的开头：里面的列已经含着前 `seq` 条改动。
    pub fn batch(&mut self, seq: u64) -> Result<(), WireError> {
        if seq < self.seq {
            return bad(format!("这一批含着前 {seq} 条改动，上一批是 {}", self.seq));
        }
        self.seq = seq;
        self.log.retain(|_, l| {
            l.retain(|_, v| v.0 > seq);
            !l.is_empty()
        });
        self.cells = self.log.values().map(|l| l.len()).sum();
        Ok(())
    }

    /// 批里的一列到了：补上比它新的改动。
    pub fn column(&mut self, at: (i32, i32), col: &mut Column) {
        for ([x, y, z], id) in self.arrived(at) {
            col.set((x & 15) as usize, y, (z & 15) as usize, id);
        }
    }

    /// 同 [`Self::column`]，列还没做好时用：返回要补上的格子，由调用方留着。
    pub fn arrived(&mut self, at: (i32, i32)) -> Vec<([i32; 3], BlockId)> {
        self.have.insert(at, self.seq);
        self.log.get(&at).into_iter().flatten().map(|(&p, &(_, id))| (p, id)).collect()
    }

    /// 这一列撤掉了。
    pub fn forget(&mut self, at: (i32, i32)) {
        self.have.remove(&at);
    }
}
