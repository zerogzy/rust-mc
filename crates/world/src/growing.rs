//! 一列里哪些格子会随机变化（庄稼、草、树苗……）。
//!
//! 随机刻每刻在每一段里乱挑几格，绝大多数挑到的不会变。人多时一刻要挑一万多格，每格去查区段、调色板、方块表，
//! 时间全花在等内存上；这里一格只占一位，挨着放，看一眼就知道要不要管它。

use crate::blocks::{flag, reg};
use crate::*;

/// 一段 16³ 格，每格一位，次序同 [`idx`]。
pub type Cells = [u64; 64];

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Growing {
    /// 哪些区段里有，按列里的下标的位（[`LevelHeight::section_y`] 换成区段 y）。
    pub mask: u128,
    /// 有的那几段，从低到高。
    cells: Vec<Cells>,
}

impl Growing {
    pub fn of(col: &Column) -> Self {
        let mut g = Self::default();
        for (i, b) in col.sections.iter().enumerate() {
            if let Some(c) = cells_of(b) {
                g.mask |= 1 << i;
                g.cells.push(c);
            }
        }
        g
    }

    /// 从低到高：列里的下标，和那一段。
    pub fn sections(&self) -> impl Iterator<Item = (usize, &Cells)> {
        let mut left = self.mask;
        self.cells.iter().map(move |c| {
            let i = left.trailing_zeros() as usize;
            left &= left - 1;
            (i, c)
        })
    }

    /// 改了第 `i` 段的第 `k` 格，现在是 `id`。
    pub(crate) fn set(&mut self, i: usize, k: usize, id: BlockId) {
        let (slot, has) = (self.slot(i), self.mask >> i & 1 != 0);
        if ticks(id) {
            if !has {
                self.mask |= 1 << i;
                self.cells.insert(slot, [0; 64]);
            }
            self.cells[slot][k >> 6] |= 1 << (k & 63);
        } else if has {
            self.cells[slot][k >> 6] &= !(1 << (k & 63));
            if self.cells[slot] == [0; 64] {
                self.mask &= !(1 << i);
                self.cells.remove(slot);
            }
        }
    }

    /// 第 `i` 段整个重看。
    pub(crate) fn rescan(&mut self, i: usize, b: &Option<SectionBlocks>) {
        let slot = self.slot(i);
        if self.mask >> i & 1 != 0 {
            self.mask &= !(1 << i);
            self.cells.remove(slot);
        }
        if let Some(c) = cells_of(b) {
            self.mask |= 1 << i;
            self.cells.insert(slot, c);
        }
    }

    /// 第 `i` 段在 `cells` 里排第几：比它低的有几段。
    fn slot(&self, i: usize) -> usize {
        (self.mask & ((1 << i) - 1)).count_ones() as usize
    }
}

/// 这一格会不会变。
#[inline]
pub fn has(c: &Cells, k: usize) -> bool {
    c[k >> 6] >> (k & 63) & 1 != 0
}

fn ticks(id: BlockId) -> bool {
    id != AIR && id != STONE && reg().state(id).flag(flag::RANDOM_TICK)
}

/// 一格都没有是 None。
fn cells_of(b: &Option<SectionBlocks>) -> Option<Cells> {
    let s = b.as_ref()?;
    // 调色板里没有会变的就不用逐格看（调色板可能留着已经没人用的旧项，所以有的话再逐格确认）
    if terrain_gen::buried(b) || !s.palette().iter().any(|&id| ticks(id)) {
        return None;
    }
    let mut c = [0; 64];
    for (k, _) in s.iter().enumerate().filter(|&(_, &id)| ticks(id)) {
        c[k >> 6] |= 1 << (k & 63);
    }
    (c != [0; 64]).then_some(c)
}
