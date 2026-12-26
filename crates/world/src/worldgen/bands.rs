//! 给没有群系、按气候带分地物的生成器用：放生成器自带的矿（[`BandOres`]，openspec 变更 earth-ores）和模组的地物，
//! 不用知道规则表里面是什么样（openspec 变更 earth-mod，design.md D8；规则见 mod-worldgen design.md D4～D6）。

use super::{Grounds, Rules, Table, Zone};
use crate::climate::Band;
use crate::generated::Generated;
use crate::height::uncell;
use crate::terrain_gen::{Ground, buried};
use crate::{AIR, BlockId, Column, reg};
use std::sync::Arc;

/// 生成器自带的矿。每个区段的矿 SHALL 只由坐标决定：没挖到的地底先不放，挖到附近才补（`ChunkGenerator::unearth`）。
pub trait BandOres: Send + Sync {
    /// 原版放置地物 `placed` 对应哪几种（按位）；没有是 0。模组按这个名字去掉它们（`neoforge:remove_features`）。
    fn rows_of(&self, placed: &str) -> u64;
    /// 把矿放进这些区段（按位）。`tops` = 3×3 列的地面高度，`off` = 这 9 列里去掉了哪几种。
    #[allow(clippy::too_many_arguments)]
    fn fill(&self, col: &mut Column, cx: i32, cz: i32, seed: u64, tops: &[i16; 9], which: u128, off: &[u64; 9]);
}

/// 一个世界的矿和模组地物。
pub struct BandFeatures {
    /// 没有模组改地物时是 None：只有自带的矿。
    rules: Option<Arc<Rules>>,
    ores: &'static dyn BandOres,
    seed: u64,
}

/// 自定义地物写的一格：(步骤, 列内下标, 方块)。
pub type Write = (u8, u32, BlockId);

impl BandFeatures {
    /// `table`、`generated` 是 `GeneratorContext` 里的那两个；`seed` 决定矿脉在哪，一个地方一套。
    pub fn new(ores: &'static dyn BandOres, table: Option<Arc<Table>>, generated: &Generated, seed: u64) -> Self {
        Self { rules: table.and_then(|t| Rules::by_band(t, generated, ores)).map(Arc::new), ores, seed }
    }

    /// [`Self::place`] 要周围几圈列的地面。
    pub fn reach(&self) -> i32 {
        self.rules.as_ref().map_or(1, |r| r.reach())
    }

    /// 刚堆好的一列（`tops` 已经填了）：在 `which`（按位）这些区段里放矿，跑自定义地物。返回自定义地物写在露着的区段里的方块，
    /// 花草和树放好以后由 [`write_features`] 写；落在共用石头区段里的记在 `Column::mods` 里。
    ///
    /// `bands` = 周围 3×3 列的气候带，`grounds` = 周围 [`Self::reach`] 圈列的地面，都是先 x 后 z。
    pub fn place(&self, col: &mut Column, c: (i32, i32), which: u128, bands: [Band; 9], grounds: Vec<&[Ground; 256]>) -> Vec<Write> {
        let Some(tops) = col.tops else { return Vec::new() };
        let Some(rules) = &self.rules else {
            self.ores.fill(col, c.0, c.1, self.seed, &tops, which, &[0; 9]);
            return Vec::new();
        };
        let ground = Grounds { height: col.height, at: c, r: rules.reach(), cols: grounds, blocks: None };
        let mut mods = rules.column(c, bands.map(Zone::Band));
        self.ores.fill(col, c.0, c.1, self.seed, &tops, which, &mods.no_ore());
        mods.ores(col, c, self.seed, which, Some(&ground));
        let (late, now): (Vec<_>, Vec<_>) = mods.customs(&tops, c, self.seed, &ground).into_iter().partition(|w| col.height.index(uncell(w.1).1 >> 4).is_some_and(|i| buried(&col.sections[i])));
        mods.keep(late.into_iter().map(|(_, k, id)| (k, id)).collect());
        col.mods = Some(Arc::new(mods));
        now
    }

    /// 这些区段（按位）里还没露出来的地底，把矿放进去。返回实际放了哪些（`ChunkGenerator::unearth`）。
    pub fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        let which = col.sections.iter().enumerate().fold(0, |m, (i, s)| m | (which >> i & 1 & buried(s) as u128) << i);
        match (col.mods.clone(), col.tops) {
            // 共用的石头区段离地面至少 3 格，四周没有空气，不用地形（mod-worldgen design.md D4）
            (Some(m), Some(tops)) => {
                self.ores.fill(col, cx, cz, self.seed, &tops, which, &m.no_ore());
                m.ores(col, (cx, cz), self.seed, which, None);
                m.unbury(col, which);
            }
            (None, Some(tops)) => self.ores.fill(col, cx, cz, self.seed, &tops, which, &[0; 9]),
            _ => {}
        }
        which
    }

    /// 现在有哪些模组的地物（`ChunkGenerator::feature_set`）。
    pub fn set(&self) -> crate::generated::Set {
        self.rules.as_ref().map(|r| r.set()).unwrap_or_default()
    }
}

/// 写自定义地物的方块。两格高的草被顶掉一半，另一半也没了。
pub fn write_features<'a>(col: &mut Column, cells: impl Iterator<Item = &'a Write>) {
    for &(_, k, id) in cells {
        let (x, y, z) = uncell(k);
        let old = col.get(x, y, z);
        if old != AIR && !reg().state(old).flag(crate::blocks::flag::SOLID_RENDER) {
            for (half, other) in [("lower", y + 1), ("upper", y - 1)] {
                if reg().is(old, "half", half) && reg().same_block(col.get(x, other, z), old) {
                    col.set(x, other, z, AIR);
                }
            }
        }
        col.set(x, y, z, id);
    }
}
