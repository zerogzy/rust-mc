//! 世界高度（openspec 变更 vanilla-terrain，design.md D1）。方法照 26.3 `LevelHeightAccessor`，校验照 `DimensionType`。
//!
//! 列里存的区段从最低的那个数起（数组下标 = 区段 y − 最低区段 y）；对外一律用世界坐标的 y 和区段 y。

use crate::{SECTION, WORLD_HEIGHT};

/// 世界从哪一层到哪一层。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LevelHeight {
    min_y: i32,
    height: i32,
}

impl Default for LevelHeight {
    fn default() -> Self {
        Self::TALL
    }
}

impl LevelHeight {
    /// 真实地球和超平坦：0 到 2047。
    pub const TALL: Self = Self { min_y: 0, height: WORLD_HEIGHT };

    /// `min_y`、`height` 都要是 16 的倍数，`height` 在 16 到 2048 之间（列最多存 128 个区段）。
    pub fn new(min_y: i32, height: i32) -> Result<Self, String> {
        if min_y % SECTION != 0 || !(-2032..=2031).contains(&min_y) {
            return Err(format!("min_y 是 {min_y}，要是 16 的倍数，在 -2032 到 2031 之间"));
        }
        if height % SECTION != 0 || !(SECTION..=WORLD_HEIGHT).contains(&height) {
            return Err(format!("height 是 {height}，要是 16 的倍数，在 16 到 {WORLD_HEIGHT} 之间"));
        }
        Ok(Self { min_y, height })
    }

    #[inline]
    pub const fn min_y(self) -> i32 {
        self.min_y
    }

    #[inline]
    pub const fn height(self) -> i32 {
        self.height
    }

    /// 最高的一格。
    #[inline]
    pub const fn max_y(self) -> i32 {
        self.min_y + self.height - 1
    }

    /// 最高的一格上面那一格。
    #[inline]
    pub const fn end(self) -> i32 {
        self.min_y + self.height
    }

    #[inline]
    pub const fn contains(self, y: i32) -> bool {
        y >= self.min_y && y < self.min_y + self.height
    }

    /// 掉到这个高度以下算进了虚空（最低一层再往下 64，26.3 `Entity.checkBelowWorld`）。
    #[inline]
    pub const fn void(self) -> f64 {
        (self.min_y - 64) as f64
    }

    /// 有几个区段。
    #[inline]
    pub const fn sections(self) -> usize {
        (self.height >> 4) as usize
    }

    /// 最低的区段 y。
    #[inline]
    pub const fn min_section(self) -> i32 {
        self.min_y >> 4
    }

    /// 区段 y → 列里的下标；不在范围里是 None。
    #[inline]
    pub const fn index(self, sy: i32) -> Option<usize> {
        let i = sy - self.min_section();
        if i >= 0 && i < self.height >> 4 { Some(i as usize) } else { None }
    }

    /// 列里的下标 → 区段 y。
    #[inline]
    pub const fn section_y(self, index: usize) -> i32 {
        index as i32 + self.min_section()
    }

    /// 从 `lo` 到 `hi`（含）碰到的区段，按下标的位；超出范围的不算。
    pub fn mask(self, lo: i32, hi: i32) -> u128 {
        let (lo, hi) = (lo.max(self.min_y), hi.min(self.max_y()));
        (lo >> 4..=hi >> 4).filter_map(|sy| self.index(sy)).fold(0, |m, i| m | 1u128 << i)
    }

    /// 从下往上的每一层。
    pub fn ys(self) -> std::ops::Range<i32> {
        self.min_y..self.end()
    }
}

/// 列内一格的编号：`x | z<<4 | y<<8`，x、z 取低 4 位。存档的区域文件也用它；y 小于 0 时高位是 1（design.md D2）。
#[inline]
pub const fn cell(x: i32, y: i32, z: i32) -> u32 {
    (x & 15) as u32 | ((z & 15) as u32) << 4 | (y as u32) << 8
}

/// [`cell`] 反过来：列内 x、世界 y、列内 z。
#[inline]
pub const fn uncell(k: u32) -> (usize, i32, usize) {
    ((k & 15) as usize, k as i32 >> 8, (k >> 4 & 15) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_round_trip() {
        for y in [-2032, -65, -64, -1, 0, 1, 319, 2047] {
            assert_eq!(uncell(cell(-3, y, 21)), (13, y, 5), "y = {y}");
        }
        // 现有世界的编号和以前写法一样
        assert_eq!(cell(3, 2047, 9), 3 | 9 << 4 | 2047 << 8);
    }

    #[test]
    fn masks_stay_inside() {
        let h = LevelHeight::new(-64, 384).unwrap();
        assert_eq!(h.mask(-73, -55), 1);
        assert_eq!(h.mask(-1, 0), 0b11000);
        assert_eq!(h.mask(311, 329), 1 << 23);
        assert_eq!(h.mask(400, 410), 0);
        assert_eq!(LevelHeight::TALL.mask(-9, 9), 1);
    }
}
