//! 沉浸原油的采油：油井（WellTileEntity）、井管（WellPipeBlock / WellPipeTileEntity）、
//! 钻井架（DerrickLogic）、抽油机（PumpjackLogic）、地震勘测仪（SeismicSurveyBlock / SeismicSurveyTileEntity）。
//!
//! 油井的字段（tech）：v0 = 还能用的管子长度（pipes）、v1 = 已钻深度（wellPipeLength）、v2 = 多铺的管子（additionalPipes）、
//! v3 = 标志（1 钻完、2 过了实体管段、4 自毁倒计时中、8 在喷）、v4 = 自毁倒计时、v5 = 喷的高度、v6 = 喷的流量（客户端）；
//! names[0] = 喷的流体；ext = [打到的油藏数 n, x0, z0, …, 实体管子的 y…]。
//! 钻井架（主方块）：v0 = 计时、v1 = 标志（1 在钻、2 在喷、4 红石关着）、v2 = 喷的流量（客户端）、v4 = 油井 y + 1（缓存）、
//! v7 = 红石反相；names[0] = 喷的流体；ext = 管道布置（下标 << 2 | 种类，只记不空的格）。
//! 抽油机（主方块）：v0 = 这一刻在抽。勘测仪：v0 = 后坐计时，物品格 0 = 装的弹。

use super::fluid::{self, Fs};
use super::machine::Mb;
use crate::item::Stack;
use crate::place::{Edits, on, withb};
use glam::IVec3;
use world::blocks::reg;
use world::{BEDROCK, BlockId};

/// 原版主世界海平面。
pub const SEA_LEVEL: i32 = 63;
pub const REQUIRED_WATER: i32 = 125;
pub const REQUIRED_CONCRETE: i32 = 125;
pub const PIPE_WORTH: i32 = 6;
pub const DEFAULT_PIPELENGTH: i32 = PIPE_WORTH * 64;
/// IPServerConfig.EXTRACTION。
pub const DERRICK_CONSUMPTION: i32 = 512;
pub const PUMPJACK_CONSUMPTION: i32 = 1024;
pub const PUMPJACK_SPEED: i32 = 15;
pub const DERRICK_TANK: i32 = 8000;
pub const ENERGY: i64 = 16000;

/// 钻井架：液体入口 (2,0,4) BACK、出口 (4,0,2) LEFT、电口 (2,1,0) UP、红石口 (0,1,1)。
pub const DERRICK_FLUID_IN: IVec3 = IVec3::new(2, 0, 4);
pub const DERRICK_FLUID_OUT: IVec3 = IVec3::new(4, 0, 2);
pub const DERRICK_ENERGY: [IVec3; 1] = [IVec3::new(2, 1, 0)];
pub const DERRICK_REDSTONE: IVec3 = IVec3::new(0, 1, 1);
pub const DERRICK_MASTER: IVec3 = IVec3::new(2, 0, 2);
/// 抽油机：电口 (2,1,5) UP、红石口 (0,1,5)、东口 (2,0,2) LEFT（往 (3,0,2) 灌）、西口 (0,0,2) RIGHT（往 (-1,0,2) 灌）、主方块 (1,0,0) 下面接井管。
pub const PUMPJACK_ENERGY: [IVec3; 1] = [IVec3::new(2, 1, 5)];
pub const PUMPJACK_REDSTONE: IVec3 = IVec3::new(0, 1, 5);
pub const PUMPJACK_EAST: IVec3 = IVec3::new(2, 0, 2);
pub const PUMPJACK_WEST: IVec3 = IVec3::new(0, 0, 2);
pub const PUMPJACK_MASTER: IVec3 = IVec3::new(1, 0, 0);

/// 管道布置（PipeConfig.Grid 69×69）。
pub const GRID: i32 = 69;
pub const PIPE_NORMAL: u8 = 1;
pub const PIPE_PERFORATED: u8 = 2;
pub const PIPE_PERFORATED_FIXED: u8 = 3;

/// 勘测仪后坐（SeismicSurveyTileEntity.DELAY）。
pub const SURVEY_DELAY: i32 = 10;

/// 油井的数据（读出来改完写回去）。
#[derive(Clone, Debug, Default)]
pub struct Well {
    pub pipes: i32,
    pub len: i32,
    pub add: i32,
    pub done: bool,
    pub past: bool,
    pub destruct: bool,
    pub timer: i32,
    pub spill: bool,
    pub spill_h: i32,
    pub spill_fluid: u16,
    pub flow: i32,
    pub tapped: Vec<(i32, i32)>,
    pub phys: Vec<i32>,
}

impl Well {
    pub fn load(t: &super::Tech) -> Well {
        let n = t.ext.first().copied().unwrap_or(0).max(0) as usize;
        let tapped = (0..n).filter_map(|i| Some((*t.ext.get(1 + 2 * i)?, *t.ext.get(2 + 2 * i)?))).collect();
        let phys = t.ext.iter().skip(1 + 2 * n).copied().collect();
        Well {
            pipes: t.v[0],
            len: t.v[1],
            add: t.v[2],
            done: t.v[3] & 1 != 0,
            past: t.v[3] & 2 != 0,
            destruct: t.v[3] & 4 != 0,
            spill: t.v[3] & 8 != 0,
            timer: t.v[4],
            spill_h: if t.v[3] & 16 != 0 { t.v[5] } else { -1 },
            flow: t.v[6],
            spill_fluid: t.names.first().map_or(0, |n| fluid::fluid(n)),
            tapped,
            phys,
        }
    }

    pub fn store(&self, t: &mut super::Tech) {
        t.v[0] = self.pipes;
        t.v[1] = self.len;
        t.v[2] = self.add;
        t.v[3] = self.done as i32 | (self.past as i32) << 1 | (self.destruct as i32) << 2 | (self.spill as i32) << 3 | ((self.spill_h >= 0) as i32) << 4;
        t.v[4] = self.timer;
        t.v[5] = self.spill_h.max(0);
        t.v[6] = self.flow;
        t.names = if self.spill_fluid != 0 { vec![fluid::fluid_name(self.spill_fluid).to_string()] } else { Vec::new() };
        t.ext.clear();
        t.ext.push(self.tapped.len() as i32);
        for &(x, z) in &self.tapped {
            t.ext.extend([x, z]);
        }
        t.ext.extend(&self.phys);
    }

    pub fn max_len(&self) -> i32 {
        DEFAULT_PIPELENGTH + self.add
    }

    /// usePipe。
    fn use_pipe(&mut self) {
        if self.done {
            return;
        }
        self.pipes -= 1;
        self.len += 1;
        if self.len >= self.max_len() {
            self.done = true;
        }
    }
}

fn is(id: BlockId, name: &str) -> bool {
    reg().block(id).name == name
}

/// 管道布置的一格（下标 = 宽 × y + x）。
pub fn grid_get(ext: &[i32], i: i32) -> u8 {
    ext.iter().find(|&&e| e >> 2 == i).map_or(0, |&e| (e & 3) as u8)
}

impl Edits<'_> {
    pub fn well_load(&self, p: IVec3) -> Well {
        self.tech_ref(p).map(Well::load).unwrap_or_default()
    }

    fn well_store(&mut self, p: IVec3, w: &Well) {
        w.store(self.tech(p));
        self.lv.mark(p);
    }

    // ---------------- 油井 ----------------

    /// WellTileEntity.tickServer。
    pub(crate) fn well_tick(&mut self, p: IVec3) -> bool {
        let mut w = self.well_load(p);
        let time = self.lv.time;
        if w.done {
            if w.tapped.is_empty() {
                return true;
            }
            for &(x, z) in &w.tapped {
                if let Some(i) = self.lv.reservoir_at(x, z) {
                    self.lv.reservoirs[i].equalize(time);
                }
            }
            let mut dirty = false;
            if time % 5 == 0 {
                let (mut spill, mut height, mut ftype) = (false, -1, 0u16);
                let up = p + IVec3::Y;
                if is(self.get(up), "well_pipe") {
                    let (valid, at) = self.pipe_connection(up);
                    let pump = matches!(super::machine::mb_of(self.get(at)), Some(Mb::Pumpjack));
                    if !valid || pump {
                        for &(x, z) in &w.tapped {
                            if let Some(i) = self.lv.reservoir_at(x, z)
                                && self.lv.res_pressure(i, x, z) > 0.0
                                && !self.lv.reservoirs[i].infinite
                            {
                                ftype = self.lv.reservoirs[i].fluid();
                                height = at.y;
                                spill = true;
                                break;
                            }
                        }
                    }
                } else {
                    let (x, z) = w.tapped[0];
                    if let Some(i) = self.lv.reservoir_at(x, z)
                        && self.lv.res_pressure(i, x, z) > 0.0
                    {
                        spill = true;
                        ftype = self.lv.reservoirs[i].fluid();
                        height = p.y + 1;
                    }
                }
                if spill != w.spill || (spill && time % 10 == 0) {
                    w.spill = spill;
                    if spill {
                        w.spill_h = height;
                        w.spill_fluid = ftype;
                    } else {
                        w.spill_h = -1;
                        w.spill_fluid = 0;
                    }
                    // getFlow（同步给客户端的喷射量）
                    w.flow = self.lv.reservoir_at(p.x, p.z).map_or(0, |i| super::reservoir::flow(self.lv.res_pressure(i, p.x, p.z)));
                    dirty = true;
                }
            }
            if w.spill {
                for &(x, z) in &w.tapped {
                    if let Some(i) = self.lv.reservoir_at(x, z) {
                        self.lv.res_extract_pressure(i, x, z);
                    }
                }
            }
            if dirty {
                self.well_store(p, &w);
            }
        } else if w.destruct {
            // advanceTimer：倒计时走完，实体管子全裂、油井变回基岩
            let fire = w.timer <= 0;
            w.timer -= 1;
            self.well_store(p, &w);
            if fire {
                for &y in &w.phys {
                    let q = IVec3::new(p.x, y, p.z);
                    let s = self.get(q);
                    if is(s, "well_pipe") {
                        self.set(q, withb(s, "broken", true));
                    }
                }
                self.set(p, BEDROCK);
                return false;
            }
        }
        true
    }

    /// WellPipeTileEntity.hasValidConnection：往上一路是井管，碰到钻井架 / 抽油机的主方块就算接上。返回（接上没有，停在哪）。
    pub(crate) fn pipe_connection(&self, p: IVec3) -> (bool, IVec3) {
        let mut at = p;
        for y in p.y + 1..self.height.end() {
            at = IVec3::new(p.x, y, p.z);
            let id = self.get(at);
            match super::machine::mb_of(id) {
                Some(Mb::Derrick) if self.mb_master(at, id).is_some_and(|(_, h)| h == DERRICK_MASTER) => return (true, at),
                Some(Mb::Pumpjack) if self.mb_master(at, id).is_some_and(|(_, h)| h == PUMPJACK_MASTER) => return (true, at),
                _ => {}
            }
            if !is(id, "well_pipe") {
                break;
            }
        }
        (false, at)
    }

    /// WellPipeTileEntity.getWell：往下一路是井管，碰到油井。
    pub(crate) fn pipe_well(&self, p: IVec3) -> Option<IVec3> {
        for y in (self.height.min_y()..p.y).rev() {
            let q = IVec3::new(p.x, y, p.z);
            let id = self.get(q);
            if is(id, "well") {
                return Some(q);
            }
            if !is(id, "well_pipe") {
                break;
            }
        }
        None
    }

    /// WellPipeBlock.onRemove：没裂的实体管子被拆，油井少一格深度（还没过实体管段时）。
    pub(crate) fn well_pipe_removed(&mut self, p: IVec3, was: BlockId) {
        if on(was, "broken") {
            return;
        }
        let Some(w) = (self.height.min_y()..p.y).rev().map(|y| IVec3::new(p.x, y, p.z)).find(|&q| is(self.get(q), "well")) else { return };
        let mut d = self.well_load(w);
        if !d.past {
            if let Some(i) = d.phys.iter().position(|&y| y == p.y) {
                d.phys.remove(i);
            }
            if d.len > 0 {
                d.len -= 1;
            }
            self.well_store(w, &d);
        }
    }

    // ---------------- 钻井架 ----------------

    /// createAndGetWell：从主方块往下找油井；碰到基岩就把它变成油井。pop = 油井还没打到油藏时按管道布置登记。
    fn derrick_well(&mut self, m: IVec3, pop: bool) -> Option<IVec3> {
        let cached = self.tech_ref(m).map_or(0, |t| t.v[4]);
        let mut well = (cached > 0).then(|| IVec3::new(m.x, cached - 1, m.z)).filter(|&q| is(self.get(q), "well"));
        if well.is_none() {
            for y in (self.height.min_y()..m.y).rev() {
                let q = IVec3::new(m.x, y, m.z);
                let id = self.get(q);
                if is(id, "well") {
                    well = Some(q);
                    break;
                } else if id == BEDROCK {
                    if let Some(s) = reg().default_of("well") {
                        self.set(q, s);
                        well = Some(q);
                    }
                    break;
                }
            }
            self.tech(m).v[4] = well.map_or(0, |q| q.y + 1);
        }
        let q = well?;
        let mut w = self.well_load(q);
        let mut dirty = false;
        if pop && w.tapped.is_empty() {
            let grid = self.tech_ref(m).map(|t| t.ext.clone()).unwrap_or_default();
            if !grid.is_empty() {
                Self::grid_to_well(m, &grid, &mut w);
            } else {
                w.tapped.push((m.x, m.z));
            }
            dirty = true;
        }
        // abortSelfDestructSequence
        if w.destruct {
            w.destruct = false;
            dirty = true;
        }
        if dirty {
            self.well_store(q, &w);
        }
        Some(q)
    }

    /// transferGridDataToWell：打孔管的格子 = 打到的油藏列；每根管子（三种都算）加一格长度。
    fn grid_to_well(m: IVec3, grid: &[i32], w: &mut Well) {
        let mut add = 0;
        let mut list = Vec::new();
        for j in 0..GRID {
            for i in 0..GRID {
                let ty = grid_get(grid, j * GRID + i);
                if ty == PIPE_PERFORATED || ty == PIPE_PERFORATED_FIXED {
                    list.push((m.x + i - GRID / 2, m.z + j - GRID / 2));
                }
                if ty > 0 {
                    add += 1;
                }
            }
        }
        w.tapped = list;
        w.add = add;
    }

    /// MessageDerrick：界面里点“设定”，存下布置，已有油井的话改它打到的油藏。
    pub fn derrick_set_grid(&mut self, m: IVec3, cells: &[(i32, u8)]) {
        if super::machine::mb_of(self.get(m)) != Some(Mb::Derrick) {
            return;
        }
        let ext: Vec<i32> = cells.iter().filter(|c| c.1 > 0 && c.0 >= 0 && c.0 < GRID * GRID).map(|&(i, t)| i << 2 | (t & 3) as i32).collect();
        self.tech(m).ext = ext.clone();
        self.lv.mark(m);
        let cached = self.tech_ref(m).map_or(0, |t| t.v[4]);
        let well = (cached > 0).then(|| IVec3::new(m.x, cached - 1, m.z)).filter(|&q| is(self.get(q), "well")).or_else(|| (self.height.min_y()..m.y).rev().map(|y| IVec3::new(m.x, y, m.z)).find(|&q| is(self.get(q), "well")));
        if let Some(q) = well {
            let mut w = self.well_load(q);
            Self::grid_to_well(m, &ext, &mut w);
            self.well_store(q, &w);
        }
    }

    /// 计时到了（advanceTimer：每 11 刻一次）。
    fn derrick_timer(&mut self, m: IVec3) -> bool {
        let t = self.tech(m);
        let fire = t.v[0] <= 0;
        t.v[0] -= 1;
        if fire {
            t.v[0] = 10;
        }
        fire
    }

    /// DerrickLogic.tickServer。
    pub(crate) fn derrick_tick(&mut self, m: IVec3, id: BlockId) {
        let rs = self.mb_rs_enabled(m, id, &[DERRICK_REDSTONE]);
        let flags = self.tech(m).v[1];
        let (last_drilling, last_spilling) = (flags & 1 != 0, flags & 2 != 0);
        let (mut drilling, mut spilling) = (false, false);
        let mut spilled = self.tech_ref(m).and_then(|t| t.names.first()).map_or(0, |n| fluid::fluid(n));
        let mut active = false;
        if m.y < SEA_LEVEL {
            if spilled == 0 {
                spilled = fluid::water();
            }
            spilling = true;
        } else {
            let has_pipe = self.lv.entities.get(&m).is_some_and(|b| b.items.first().is_some_and(|s| s.is_some()));
            let well = self.derrick_well(m, has_pipe);
            if rs && self.mb_extract(m, DERRICK_CONSUMPTION, true) >= DERRICK_CONSUMPTION
                && let Some(wp) = well
            {
                let mut w = self.well_load(wp);
                if w.len < w.max_len() {
                    if w.pipes <= 0 && has_pipe {
                        let be = self.entity(m);
                        if let Some(s) = be.items[0] {
                            be.items[0] = s.with(s.count - 1);
                            w.pipes = PIPE_WORTH;
                            active = true;
                        }
                    }
                    if w.pipes > 0 {
                        let real = (m.y - 1) - wp.y;
                        let tank = self.tech(m).tanks[0];
                        if (w.phys.len() as i32) < real && w.len < real {
                            if tank.amount >= REQUIRED_CONCRETE {
                                self.mb_extract(m, DERRICK_CONSUMPTION, false);
                                if self.derrick_timer(m) {
                                    for y in ((wp.y + 1)..m.y).rev() {
                                        let q = IVec3::new(m.x, y, m.z);
                                        let s = self.get(q);
                                        if s == BEDROCK || is(s, "well") {
                                            break;
                                        } else if !(is(s, "well_pipe") && !on(s, "broken")) {
                                            if let Some(pipe) = reg().default_of("well_pipe") {
                                                // 先记上（换方块时井管的拆除钩子会看油井）
                                                w.phys.push(y);
                                                self.well_store(wp, &w);
                                                self.set(q, pipe);
                                                w = self.well_load(wp);
                                            }
                                            self.tech(m).tanks[0].drain(REQUIRED_CONCRETE, true);
                                            w.use_pipe();
                                            break;
                                        }
                                    }
                                    if w.phys.len() as i32 >= real && w.len >= real {
                                        w.past = true;
                                    }
                                }
                                active = true;
                                drilling = true;
                            }
                        } else {
                            if tank.amount > 0 && fluid::fluid_name(tank.fluid) == "immersiveengineering:concrete" {
                                // 多出来的混凝土倒掉
                                let t = self.tech(m);
                                let n = t.tanks[0].amount;
                                t.tanks[0].drain(n, true);
                                active = true;
                            }
                            if self.tech(m).tanks[0].amount >= REQUIRED_WATER {
                                self.mb_extract(m, DERRICK_CONSUMPTION, false);
                                if self.derrick_timer(m) {
                                    // restorePhysicalPipeProgress
                                    for i in 1..w.len.min(real) {
                                        let q = m - IVec3::Y * i;
                                        if !is(self.get(q), "well_pipe")
                                            && let Some(pipe) = reg().default_of("well_pipe")
                                        {
                                            self.set(q, pipe);
                                        }
                                    }
                                    self.tech(m).tanks[0].drain(REQUIRED_WATER, true);
                                    w.use_pipe();
                                }
                                active = true;
                                drilling = true;
                            }
                        }
                    }
                }
                self.well_store(wp, &w);
            }
            if let Some(wp) = well
                && {
                    let w = self.well_load(wp);
                    w.len == w.max_len()
                }
            {
                self.derrick_output(m, id, &mut spilling, &mut spilled);
            }
        }
        if spilling && spilled == 0 {
            spilled = fluid::fluid("immersivepetroleum:crudeoil");
        }
        if !spilling && spilled != 0 {
            spilled = 0;
        }
        // getReservoirFlow（客户端喷射粒子用）
        let flow = match self.lv.reservoir_at(m.x, m.z) {
            Some(i) if m.y >= SEA_LEVEL => super::reservoir::flow(self.lv.res_pressure(i, m.x, m.z)),
            _ => 10,
        };
        let t = self.tech(m);
        let was = t.v[1];
        t.v[1] = drilling as i32 | (spilling as i32) << 1 | (!rs as i32) << 2;
        t.v[2] = flow;
        t.names = if spilled != 0 { vec![fluid::fluid_name(spilled).to_string()] } else { Vec::new() };
        if active || was != t.v[1] || last_drilling != drilling || last_spilling != spilling {
            self.lv.mark(m);
        }
    }

    /// outputReservoirFluid：各油藏按压力喷出来，往 (4,0,2) 左边那格灌；灌不完 / 没东西接 = 在喷。
    fn derrick_output(&mut self, m: IVec3, id: BlockId, spilling: &mut bool, spilled: &mut u16) {
        let Some(wp) = self.derrick_well(m, true) else { return };
        let w = self.well_load(wp);
        let (mut f, mut amount) = (0u16, 0);
        for &(x, z) in &w.tapped {
            let Some(i) = self.lv.reservoir_at(x, z) else { continue };
            let r = &self.lv.reservoirs[i];
            if r.infinite {
                continue;
            }
            if f == 0 {
                f = r.fluid();
            } else if r.fluid() != f {
                continue;
            }
            amount += self.lv.res_extract_pressure(i, x, z);
        }
        if f != 0 && amount > 0 {
            let out = self.mb_abs(m, id, DERRICK_FLUID_OUT + IVec3::X);
            let side = self.mb_dir(m, id, IVec3::NEG_X);
            match (out, side) {
                (Some(q), Some(s)) if self.fluid_cap(q, s) => {
                    let got = self.fluid_fill(q, s, Fs::new(f, amount), true);
                    *spilling = amount - got > 0;
                }
                _ => *spilling = true,
            }
        }
        if *spilling && f != 0 && amount > 0 && *spilled != f {
            *spilled = f;
        }
        if !*spilling && *spilled != 0 {
            *spilled = 0;
        }
    }

    /// acceptsFluid：钻实体管段时只收混凝土，之后只收水，都只收还差的那么多。
    fn derrick_accepts(&mut self, m: IVec3, f: Fs) -> bool {
        if f.is_empty() {
            return false;
        }
        let Some(wp) = self.derrick_well(m, false) else { return false };
        let name = fluid::fluid_name(f.fluid);
        let (concrete, water) = (name == "immersiveengineering:concrete", f.fluid == fluid::water());
        if !concrete && !water {
            return false;
        }
        let w = self.well_load(wp);
        let real = (m.y - 1) - wp.y;
        let tank = self.tech(m).tanks[0];
        let need_c = REQUIRED_CONCRETE * (real - w.len);
        if need_c > 0 && concrete {
            if (!tank.is_empty() && f.fluid != tank.fluid) || tank.amount >= need_c {
                return false;
            }
            return need_c >= f.amount;
        }
        if need_c <= 0 {
            let need_w = REQUIRED_WATER * (w.max_len() - w.len);
            if need_w > 0 && water {
                if (!tank.is_empty() && f.fluid != tank.fluid) || tank.amount >= need_w {
                    return false;
                }
                return need_w >= f.amount;
            }
        }
        false
    }

    /// 液体入口（fillOnly，FluidTankFiltered）。
    pub fn derrick_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        if !self.derrick_accepts(m, f) {
            return 0;
        }
        let got = self.tech(m).tanks[0].fill(f, DERRICK_TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }

    /// DerrickLogic.onRemoved：钻到一半拆了，油井开始 5 分钟倒计时；还没钻就直接变回基岩。
    pub(crate) fn derrick_removed(&mut self, m: IVec3) {
        let Some(wp) = (self.height.min_y()..m.y).rev().map(|y| IVec3::new(m.x, y, m.z)).find(|&q| is(self.get(q), "well")) else { return };
        let mut w = self.well_load(wp);
        if w.done {
            return;
        }
        if w.len > 0 {
            w.destruct = true;
            w.timer = 6000;
            self.well_store(wp, &w);
        } else {
            self.set(wp, BEDROCK);
        }
    }

    // ---------------- 抽油机 ----------------

    /// PumpjackLogic.tickServer。
    pub(crate) fn pumpjack_tick(&mut self, m: IVec3, id: BlockId) {
        let rs = self.mb_rs_enabled(m, id, &[PUMPJACK_REDSTONE]);
        let mut active = false;
        let below = m - IVec3::Y;
        if rs
            && is(self.get(below), "well_pipe")
            && let Some(wp) = self.pipe_well(below)
            && self.mb_extract(m, PUMPJACK_CONSUMPTION, true) >= PUMPJACK_CONSUMPTION
        {
            let w = self.well_load(wp);
            // 还有压力的油藏：抽油机扛不住，不抽
            let pressurized = w.tapped.iter().any(|&(x, z)| self.lv.reservoir_at(x, z).is_some_and(|i| self.lv.res_pressure(i, x, z) > 0.0 && !self.lv.reservoirs[i].infinite));
            if !pressurized {
                let ports = [
                    (self.mb_abs(m, id, PUMPJACK_EAST + IVec3::X), self.mb_dir(m, id, IVec3::NEG_X)),
                    (self.mb_abs(m, id, PUMPJACK_WEST - IVec3::X), self.mb_dir(m, id, IVec3::X)),
                ];
                for &(x, z) in &w.tapped {
                    let Some(i) = self.lv.reservoir_at(x, z) else { continue };
                    let f = self.lv.reservoirs[i].fluid();
                    if self.lv.reservoirs[i].infinite {
                        let amount = self.lv.reservoirs[i].inf_flow;
                        for &(q, s) in &ports {
                            if let (Some(q), Some(s)) = (q, s)
                                && self.fluid_cap(q, s)
                                && amount > 0
                            {
                                active |= self.fluid_fill(q, s, Fs::new(f, amount), true) > 0;
                            }
                        }
                    } else {
                        let mut left = self.lv.reservoirs[i].extract(PUMPJACK_SPEED, false);
                        for &(q, s) in &ports {
                            if let (Some(q), Some(s)) = (q, s)
                                && self.fluid_cap(q, s)
                                && left > 0
                            {
                                let accepted = self.fluid_fill(q, s, Fs::new(f, left), false);
                                if accepted > 0 {
                                    let got = self.fluid_fill(q, s, Fs::new(f, left.min(accepted)), true);
                                    self.lv.reservoirs[i].extract(got, true);
                                    left -= got;
                                    active = true;
                                }
                            }
                        }
                    }
                }
                if active {
                    self.mb_extract(m, PUMPJACK_CONSUMPTION, false);
                }
            }
        }
        let t = self.tech(m);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(m);
        }
    }

    // ---------------- 地震勘测仪 ----------------

    /// 勘测仪的主方块（最下面那格）。
    pub(crate) fn survey_master(&self, p: IVec3, id: BlockId) -> IVec3 {
        if !on(id, "slave") {
            return p;
        }
        (1..3).map(|i| p - IVec3::Y * i).find(|&q| reg().same_block(self.get(q), id) && !on(self.get(q), "slave")).unwrap_or(p)
    }

    /// SeismicSurveyBlock.setPlacedBy：上面两格是占位。
    pub(crate) fn survey_placed(&mut self, p: IVec3, state: BlockId) {
        for i in 1..=2 {
            self.set(p + IVec3::Y * i, withb(state, "slave", true));
        }
    }

    /// SeismicSurveyBlock.playerWillDestroy：拆哪一格三格一起没；主方块掉自己和装着的弹。
    pub(crate) fn survey_broken(&mut self, p: IVec3, was: BlockId) {
        let base = if on(was, "slave") {
            match (1..3).map(|i| p - IVec3::Y * i).find(|&q| reg().same_block(self.get(q), was) && !on(self.get(q), "slave")) {
                Some(b) => b,
                None => return,
            }
        } else {
            p
        };
        for i in 0..3 {
            let q = base + IVec3::Y * i;
            if q != p && reg().same_block(self.get(q), was) {
                if q == base {
                    // 拆的是上面的占位：主方块照样掉（destroyBlock(p, !creative)）
                    if let Some(s) = Stack::named("seismic_survey", 1) {
                        self.lv.events.push(crate::level::Event::Pop { pos: q, stack: s });
                    }
                    if let Some(s) = self.lv.entities.get_mut(&q).and_then(|b| b.items.first_mut()?.take()) {
                        self.lv.events.push(crate::level::Event::Pop { pos: q, stack: s });
                    }
                }
                let left = self.leftover(self.get(q));
                self.set(q, left);
            }
        }
    }

    /// SeismicSurveyTileEntity.tickServer。
    pub(crate) fn survey_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        if on(id, "slave") {
            return false;
        }
        let t = self.tech(p);
        if t.v[0] > 0 {
            t.v[0] -= 1;
            self.lv.mark(p);
        }
        true
    }

    /// SeismicSurveyTileEntity.interact。返回 true = 用掉了这次右键。
    pub(crate) fn survey_use(&mut self, p: IVec3, id: BlockId, h: &mut crate::uses::Hand) -> bool {
        let m = self.survey_master(p, id);
        if self.tech_ref(m).is_some_and(|t| t.v[0] > 0) {
            return false;
        }
        let be = self.entity(m);
        if be.items.is_empty() {
            be.items.push(None);
        }
        let stack = be.items[0];
        let buckshot = |s: &Stack| s.name() == "bullet_buckshot";
        if h.shift && stack.is_some() {
            h.give.extend(self.entity(m).items[0].take());
            self.lv.mark(m);
            return true;
        }
        if h.held.is_none() {
            let Some(s) = stack else { return false };
            if !buckshot(&s) {
                h.give.extend(self.entity(m).items[0].take());
                self.lv.mark(m);
                self.lv.sound(m, "entity.item.pickup", 0.5, 0.25);
                self.lv.sound(m, "block.note_block.iron_xylophone", 0.25, 0.1);
                return true;
            }
            // 开枪：后坐、壳留下、烟一圈、震一下；勘测结果掉给玩家
            self.tech(m).v[0] = SURVEY_DELAY;
            self.entity(m).items[0] = Stack::named("empty_shell", 1);
            self.lv.mark(m);
            let d = (h.eye - (m.as_dvec3() + 0.5)).length();
            let vol = 1.0 - (d / 3.0).clamp(0.0, 0.85) as f32;
            self.lv.sound(m, "immersiveengineering:revolver_fire", vol, 0.5);
            self.lv.events.push(crate::level::Event::Survey { pos: m, dist: d as f32 });
            let res = self.lv.survey(m.x, m.z);
            if let Some(s) = Stack::named("survey_result", 1) {
                h.give.push(Stack { tag: super::data_tag(&super::ItemData::Survey(res)), ..s });
            }
            return true;
        }
        let held = h.held.unwrap();
        if buckshot(&held) && stack.is_none() {
            self.entity(m).items[0] = Some(Stack { count: 1, ..held });
            h.spend();
            self.lv.mark(m);
            return true;
        }
        false
    }

    /// 拆勘测仪 / 别的方块挡在上面了：主方块的东西掉出来（onRemove）。
    pub(crate) fn survey_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        if on(id, "slave") {
            return Some(Vec::new());
        }
        let mut v: Vec<Stack> = Stack::named("seismic_survey", 1).into_iter().collect();
        if let Some(s) = self.lv.entities.get_mut(&p).and_then(|b| b.items.first_mut()?.take()) {
            v.push(s);
        }
        Some(v)
    }
}
