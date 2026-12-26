//! 站不住的时候不当场掉、排一个计划刻等下一刻再掉的方块（openspec 变更 vanilla-redstone，design.md D6）：甘蔗、仙人掌、
//! 竹子、紫颂、长藤类、大型垂滴叶的茎、苔藓须、滴水石锥、耕地、土径、脚手架。于是一根甘蔗从下往上一刻掉一节。
//!
//! 照抄原版 26.3 `world/level/block/{SugarCaneBlock,CactusBlock,BambooStalkBlock,ChorusPlantBlock,ChorusFlowerBlock,
//! GrowingPlantBlock,GrowingPlantHeadBlock,GrowingPlantBodyBlock,BigDripleafStemBlock,HangingMossBlock,SpeleothemBlock,
//! FarmlandBlock,PathBlock,ScaffoldingBlock}` 的 `updateShape`、`tick`。
//! 改动：下落的钟乳石砸到人不掉血（下落方块没有存伤害的地方）。

use crate::place::{DOWN, Edits, HORIZONTAL, UP, dir_named, growing, num, vec, withb};
use glam::IVec3;
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::{Block, opposite, reg};

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// 不归这里管。
    No,
    /// 哪边的邻居变了都看一次。
    Any,
    /// 紫颂花：上面的不看。
    NotUp,
    /// 大型垂滴叶的茎：只看上下。
    Vertical,
    /// 长藤类：只看来自根的那边。
    Root(usize),
    /// 耕地、土径：只看上面，变回泥土。
    Soil,
    Spike,
    Scaffold,
}

static HOW: LazyLock<Vec<How>> = LazyLock::new(|| reg().blocks.iter().map(how_of).collect());

fn how_of(b: &Block) -> How {
    let is = |c: &str| b.is(c);
    if ["SugarCaneBlock", "CactusBlock", "BambooStalkBlock", "ChorusPlantBlock", "HangingMossBlock"].iter().any(|c| is(c)) {
        How::Any
    } else if is("ChorusFlowerBlock") {
        How::NotUp
    } else if is("BigDripleafStemBlock") {
        How::Vertical
    } else if is("GrowingPlantBlock") {
        growing(b).map_or(How::No, |(_, _, g)| How::Root(opposite(g)))
    } else if is("FarmlandBlock") || is("PathBlock") {
        How::Soil
    } else if is("SpeleothemBlock") {
        How::Spike
    } else if is("ScaffoldingBlock") {
        How::Scaffold
    } else {
        How::No
    }
}

fn how(id: BlockId) -> How {
    HOW[reg().state(id).block as usize]
}

pub(crate) fn is_scaffold(id: BlockId) -> bool {
    how(id) == How::Scaffold
}

fn tip(id: BlockId) -> usize {
    dir_named(reg().get(id, "vertical_direction").unwrap_or("up"))
}

impl Edits<'_> {
    /// `d` 那边的邻居变了：站不住就排上计划刻，形状保持 `Some(..)`；None = 照平常算形状。
    pub(crate) fn crumble_shape(&mut self, id: BlockId, p: IVec3, d: usize) -> Option<BlockId> {
        let how = how(id);
        let looks = match how {
            How::No => return None,
            How::Scaffold => {
                self.lv.schedule(p, 1, 0, false);
                return Some(id);
            }
            How::Any => true,
            How::NotUp => d != UP,
            How::Vertical => !HORIZONTAL.contains(&d),
            How::Root(r) => d == r,
            How::Soil => d == UP,
            How::Spike => {
                let falling = tip(id) == DOWN && self.lv.scheduled(p);
                if falling && !HORIZONTAL.contains(&d) {
                    return Some(id);
                }
                d == opposite(tip(id))
            }
        };
        if !looks || self.survives(id, p) {
            return None;
        }
        self.lv.schedule(p, if how == How::Spike && tip(id) == DOWN { 2 } else { 1 }, 0, false);
        if reg().block(id).is("HangingMossBlock") {
            return Some(withb(id, "tip", !reg().same_block(self.get(p + vec(DOWN)), id)));
        }
        Some(id)
    }

    /// 计划刻到了。返回 false = 不归这里管。
    pub(crate) fn crumble_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        match how(id) {
            How::No => return false,
            How::Scaffold => {
                let new = self.scaffold_state(id, p);
                if num(new, "distance") < 7 {
                    self.set(p, new);
                } else if num(id, "distance") == 7 {
                    self.fall(p, new);
                } else {
                    self.destroy(p, id, None, true);
                }
            }
            How::Spike if tip(id) == DOWN => {
                // 整串一起落，到尖为止
                let mut q = p;
                loop {
                    let s = self.get(q);
                    if how(s) != How::Spike || tip(s) != DOWN {
                        break;
                    }
                    let last = reg().get(s, "thickness").is_some_and(|t| t.starts_with("tip"));
                    self.fall(q, s);
                    if last {
                        break;
                    }
                    q += vec(DOWN);
                }
            }
            _ if self.survives(id, p) => {}
            How::Soil => self.set(p, crate::food::fd::soil(id)),
            _ => self.destroy(p, id, None, true),
        }
        true
    }
}
