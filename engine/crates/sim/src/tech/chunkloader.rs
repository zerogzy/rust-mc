//! 共振观测器 / 区块加载器（ChunkLoaderLogic）。
//!
//! 每刻吃 resonanz_observer_consumption = 128 FE；计时（v[1]）走完就吃一张纸续 60 秒，并强制加载主方块周围
//! ±32 格所在的区块（原版 IntStream.range 不含上界，照抄：实际是 4×4 个区块，偏西北）。没电、关了、没纸 = 放掉。
//! v[0] = renderAsActive（模型里的纸），各格方块属性 active 跟着它。
//! 强制加载的区块记在 Level.forced（主方块 → 区块范围）；读档时按计时 > 0 重建（等于原版 TicketController 的检查）。

use super::machine::Mb;
use crate::item::Stack;
use crate::place::Edits;
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

pub const ENERGY: i64 = 32000;
pub const CONSUMPTION: i64 = 128;
pub const PAPER_SECONDS: i32 = 60;
pub const RADIUS: i32 = 32;
pub const ENERGY_INPUT: IVec3 = IVec3::new(2, 1, 1);
pub const REDSTONE: IVec3 = IVec3::new(0, 1, 2);
/// INPUT_POS (0,1,1) RIGHT（模板 -x）。
pub const INPUT: (IVec3, IVec3) = (IVec3::new(0, 1, 1), IVec3::NEG_X);
/// ChunkLoaderMenu.CRYSTAL_POS。
pub const CRYSTAL: IVec3 = IVec3::new(1, 3, 1);

/// IETags.observerMaterial / paper（c:paper）。
pub fn is_paper(s: &Stack) -> bool {
    s.name() == "paper"
}

/// getChunks：[x0, x1) × [z0, z1) 的区块。
pub fn chunks(m: IVec3) -> [i32; 4] {
    [(m.x - RADIUS) >> 4, (m.x + RADIUS) >> 4, (m.z - RADIUS) >> 4, (m.z + RADIUS) >> 4]
}

impl Edits<'_> {
    pub(crate) fn chunk_loader_tick(&mut self, m: IVec3, id: BlockId) {
        let was = self.tech(m).v[0] != 0;
        let enabled = self.mb_rs_enabled(m, id, Mb::ChunkLoader.rs_ports());
        let active = if enabled && self.tech(m).energy >= CONSUMPTION {
            let t = self.tech(m);
            t.energy -= CONSUMPTION;
            if t.v[1] > 0 {
                t.v[1] -= 1;
            }
            if t.v[1] <= 0 {
                let paper = self.lv.entities[&m].items[0];
                if let Some(p) = paper {
                    self.entity(m).items[0] = p.with(p.count - 1);
                    self.tech(m).v[1] = 20 * PAPER_SECONDS;
                    self.force_chunks(m, true);
                } else {
                    self.force_chunks(m, false);
                }
            }
            self.lv.mark(m);
            self.tech(m).v[1] > 0
        } else {
            self.force_chunks(m, false);
            false
        };
        if active != was {
            self.tech(m).v[0] = active as i32;
            self.lv.mark(m);
            self.mb_set_active(m, id, active);
        }
    }

    fn force_chunks(&mut self, m: IVec3, add: bool) {
        // 主方块位置用 MASTER_OFFSET（模板主方块本身）
        if add {
            self.lv.forced.insert(m, chunks(m));
        } else {
            self.lv.forced.remove(&m);
        }
    }

    /// onRemoved。
    pub(crate) fn chunk_loader_removed(&mut self, m: IVec3) {
        self.lv.forced.remove(&m);
    }

    /// 范围内别的会走刻的方块实体，按方块名分组（ChunkLoaderMenu.blockEntityList）。
    pub fn chunk_loader_nearby(&self, m: IVec3) -> Vec<(&'static str, Vec<IVec3>)> {
        let [x0, x1, z0, z1] = chunks(m);
        let mut out: Vec<(&'static str, Vec<IVec3>)> = Vec::new();
        let mut list: Vec<IVec3> = self.lv.tickers.iter().copied().filter(|p| *p != m && (x0..x1).contains(&(p.x >> 4)) && (z0..z1).contains(&(p.z >> 4))).collect();
        list.sort_by_key(|p| (p.x, p.y, p.z));
        for p in list {
            let b = reg().block(self.get(p)).name;
            match out.iter_mut().find(|(k, _)| *k == b) {
                Some((_, v)) => v.push(p),
                None => out.push((b, vec![p])),
            }
        }
        out
    }
}
