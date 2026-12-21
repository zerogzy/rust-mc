//! 沉浸原油的炼油设备：蒸馏塔（DistillationTowerLogic）、焦化装置（CokerUnitLogic + CokingChamber）、
//! 加氢处理器（HydroTreaterLogic）、储油罐（OilTankLogic）。
//!
//! 蒸馏塔：tanks[0] = 原料罐，tanks[1..] = 产物的多液体罐（MultiFluidTankFiltered：同种的加上，新的插到最前，取的是最后一种）；
//!   格子 0 满桶进、1 空桶出、2 空桶进、3 满桶出；v[0] = wasActive。
//! 焦化装置：tanks = [原料缓冲, 产物缓冲, 焦化室 A, 焦化室 B]；格子 0 原料、1~4 同蒸馏塔；
//!   ext = 两个焦化室各 5 个数 [状态, 原料数, 产物数, 计时, 配方+1]。
//! 加氢处理器：tanks = [主, 副, 产物]；v[0] = wasActive。
//! 储油罐：tanks[0]；v[0] = 四个可调口 A~D 的方向（位 1 = 出），v[7] = 红石反相（disabledByDefault）。

use super::fluid::{self, Fs, Tank};
use super::machine::Mb;
use super::process::Proc;
use super::recipe::{self, COKING, DISTILL, HYDRO};
use crate::item::Stack;
use crate::place::Edits;
use crate::uses::{Did, Hand};
use glam::{DVec3, IVec3};
use world::BlockId;

// ---------------- 蒸馏塔 ----------------

pub const DT_TANK: i32 = 24000;
pub const DT_ENERGY: i64 = 16000;
/// Fluid_IN (3,0,3) LEFT、Fluid_OUT (1,0,3) BACK、Item_OUT (0,0,1)、ENERGY_IN (3,1,3)、REDSTONE_IN (0,1,3)。
pub const DT_FLUID_IN: (IVec3, IVec3) = (IVec3::new(3, 0, 3), IVec3::X);
pub const DT_FLUID_OUT: (IVec3, IVec3) = (IVec3::new(1, 0, 3), IVec3::Z);
const DT_ITEM_OUT: IVec3 = IVec3::new(0, 0, 1);
pub const DT_ENERGY_IN: [IVec3; 1] = [IVec3::new(3, 1, 3)];
pub const DT_REDSTONE: IVec3 = IVec3::new(0, 1, 3);

// ---------------- 焦化装置 ----------------

pub const CK_BUFFER: i32 = 16000;
pub const CK_CHAMBER_TANK: i32 = 8000;
pub const CK_CHAMBER_CAP: i32 = 64;
pub const CK_ENERGY: i64 = 24000;
/// 两个焦化室的出料口（往下掉）。
pub const CK_CHAMBER_OUT: [IVec3; 2] = [IVec3::new(2, 0, 2), IVec3::new(6, 0, 2)];
pub const CK_FLUID_IN: (IVec3, IVec3) = (IVec3::new(2, 0, 4), IVec3::Z);
pub const CK_FLUID_OUT: (IVec3, IVec3) = (IVec3::new(5, 0, 4), IVec3::Z);
pub const CK_ITEM_IN: (IVec3, IVec3) = (IVec3::new(3, 0, 4), IVec3::Z);
pub const CK_ENERGY_IN: [IVec3; 2] = [IVec3::new(6, 1, 4), IVec3::new(7, 1, 4)];
pub const CK_REDSTONE: IVec3 = IVec3::new(6, 1, 4);

/// CokingChamber.State。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Standby,
    Processing,
    DrainResidue,
    Flooding,
    Dumping,
}

/// 一个焦化室（CokingChamber）；液体在 tanks[2 + i]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chamber {
    pub stage: Stage,
    pub input: i32,
    pub output: i32,
    pub timer: i32,
    pub recipe: Option<usize>,
}

impl Chamber {
    pub fn load(ext: &[i32], i: usize) -> Chamber {
        let g = |k: usize| ext.get(i * 5 + k).copied().unwrap_or(0);
        let stage = [Stage::Standby, Stage::Processing, Stage::DrainResidue, Stage::Flooding, Stage::Dumping][g(0).clamp(0, 4) as usize];
        Chamber { stage, input: g(1), output: g(2), timer: g(3), recipe: (g(4) > 0).then(|| g(4) as usize - 1).filter(|&r| r < COKING.len()) }
    }

    fn store(&self, ext: &mut Vec<i32>, i: usize) {
        if ext.len() < 10 {
            ext.resize(10, 0);
        }
        ext[i * 5..i * 5 + 5].copy_from_slice(&[self.stage as i32, self.input, self.output, self.timer, self.recipe.map_or(0, |r| r as i32 + 1)]);
    }

    /// getTotalAmount。
    pub fn total(&self) -> i32 {
        self.input + self.output
    }
}

// ---------------- 加氢处理器 ----------------

pub const HT_TANK: i32 = 12000;
pub const HT_ENERGY: i64 = 8000;
pub const HT_FLUID_IN_A: (IVec3, IVec3) = (IVec3::new(1, 0, 3), IVec3::Z);
pub const HT_FLUID_IN_B: (IVec3, IVec3) = (IVec3::new(2, 2, 1), IVec3::Y);
pub const HT_FLUID_OUT: (IVec3, IVec3) = (IVec3::new(0, 1, 2), IVec3::Y);
const HT_ITEM_OUT: IVec3 = IVec3::new(0, 0, 2);
pub const HT_ENERGY_IN: [IVec3; 1] = [IVec3::new(2, 2, 3)];
pub const HT_REDSTONE: IVec3 = IVec3::new(0, 1, 3);

// ---------------- 储油罐 ----------------

pub const OT_TANK: i32 = 1_024_000;
pub const OT_MASTER: IVec3 = IVec3::new(2, 0, 3);
/// TOP、BOTTOM、DYNAMIC_A~D（位置、朝外的面）。
pub const OT_PORTS: [(IVec3, IVec3); 6] = [
    (IVec3::new(2, 2, 3), IVec3::Y),
    (IVec3::new(2, 0, 3), IVec3::NEG_Y),
    (IVec3::new(0, 1, 2), IVec3::NEG_X),
    (IVec3::new(4, 1, 2), IVec3::X),
    (IVec3::new(0, 1, 4), IVec3::NEG_X),
    (IVec3::new(4, 1, 4), IVec3::X),
];
pub const OT_REDSTONE: [IVec3; 2] = [IVec3::new(2, 2, 5), IVec3::new(2, 2, 2)];
/// 新罐子：B、C 出，A、D 进。
pub const OT_DEFAULT_PORTS: i32 = 0b0110;

/// 这个口是不是出口（TOP 永远进，BOTTOM 永远出）。
pub fn ot_port_out(v0: i32, port: usize) -> bool {
    match port {
        0 => false,
        1 => true,
        _ => v0 & (1 << (port - 2)) != 0,
    }
}

/// FluidType.isLighterThanAir（储油罐不装）。
pub fn lighter_than_air(f: u16) -> bool {
    matches!(fluid::fluid_name(f), "immersivepetroleum:petroleum_gas" | "mekanism:steam")
}

// ---------------- 多液体罐 ----------------

/// 多液体罐里一共多少（tanks[from..]）。
pub fn multi_total(t: &[Tank], from: usize) -> i32 {
    t.iter().skip(from).map(|x| x.amount).sum()
}

/// MultiFluidTankFiltered.fill：同种的加上，新的插到最前面。
fn multi_fill(t: &mut Vec<Tank>, from: usize, cap: i32, f: Fs, exec: bool) -> i32 {
    let n = f.amount.min(cap - multi_total(t, from)).max(0);
    if !exec || n == 0 || f.fluid == 0 {
        return if f.fluid == 0 { 0 } else { n };
    }
    if let Some(x) = t.iter_mut().skip(from).find(|x| x.fluid == f.fluid) {
        x.amount += n;
    } else {
        t.insert(from, Tank { fluid: f.fluid, amount: n });
    }
    n
}

/// drain(max)：最后一种。
pub fn multi_drain_last(t: &mut Vec<Tank>, from: usize, max: i32, exec: bool) -> Fs {
    if t.len() <= from {
        return Fs::default();
    }
    let x = t.last_mut().unwrap();
    let a = max.min(x.amount).max(0);
    let out = Fs::new(x.fluid, a);
    if exec {
        x.amount -= a;
        if x.amount <= 0 {
            t.pop();
        }
    }
    if a > 0 { out } else { Fs::default() }
}

/// drain(FluidStack)：那一种。
fn multi_drain(t: &mut Vec<Tank>, from: usize, f: Fs) {
    if let Some(i) = (from..t.len()).find(|&i| t[i].fluid == f.fluid) {
        t[i].amount -= f.amount.min(t[i].amount);
        if t[i].amount <= 0 {
            t.remove(i);
        }
    }
}

/// FluidHelper.tryDrainContainer（只认桶）：满桶倒进罐里，空桶放到 `out` 格。
fn drain_container(tank: &mut Tank, cap: i32, items: &mut [crate::item::Slot], slot_in: usize, slot_out: usize, ok: impl Fn(u16) -> bool) -> bool {
    let Some(s) = items[slot_in] else { return false };
    let Some(f) = fluid::bucket_fluid(s.id) else { return false };
    if !ok(f) || tank.clone().fill(Fs::new(f, 1000), cap, false) != 1000 {
        return false;
    }
    let empty = Stack::named("bucket", 1).unwrap();
    match items[slot_out] {
        None => items[slot_out] = Some(empty),
        Some(o) if o.id == empty.id && o.count < crate::item::max_stack(o.id) => items[slot_out] = Some(o.with(o.count + 1).unwrap()),
        _ => return false,
    }
    tank.fill(Fs::new(f, 1000), cap, true);
    items[slot_in] = s.with(s.count - 1);
    true
}

impl Edits<'_> {
    /// 往模板里 `at`（`face` 那面朝外）的外面推液体，最多 `max`；对着沉浸工程的管子带压。返回推出去多少。
    fn ip_push(&mut self, m: IVec3, id: BlockId, (at, face): (IVec3, IVec3), f: Fs, max: i32) -> i32 {
        let (Some(q), Some(d)) = (self.mb_abs(m, id, at), self.mb_dir(m, id, face)) else { return 0 };
        let q = q + crate::place::vec(d);
        let out = Fs::new(f.fluid, f.amount.min(max));
        let accepted = self.fluid_fill(q, d ^ 1, out, false);
        if accepted <= 0 {
            return 0;
        }
        let press = super::pipes::is_fluid_pipe(self.get(q));
        self.fluid_fill(q, d ^ 1, Fs { press, ..out.with(out.amount.min(accepted)) }, true)
    }

    /// DistillationTowerProcess / HydroTreaterProcess.outputItem：往右手边（镜像了左手边）那格的容器里放，放不下扔出来。
    fn ip_output_item(&mut self, m: IVec3, id: BlockId, item_out: IVec3, s: Stack) {
        let (Some(base), Some(out_dir), Some(front)) = (self.mb_abs(m, id, item_out), self.mb_dir(m, id, IVec3::NEG_X), self.mb_dir(m, id, IVec3::NEG_Z)) else { return };
        let o = crate::place::vec(out_dir);
        let p = base + o;
        let left = if self.is_container(p) { self.put_into(p, out_dir ^ 1, s) } else { Some(s) };
        let Some(s) = left else { return };
        let f = crate::place::vec(front);
        // 没镜像时右手边 = front 逆时针转
        let mirrored = o != IVec3::new(f.z, 0, -f.x);
        let facing = if mirrored { -f } else { f };
        let mut x = p.x as f64 + 0.5;
        let y = p.y as f64 + 0.25;
        let mut z = p.z as f64 + 0.5;
        if facing.x == 0 {
            x = p.x as f64 + if facing.z > 0 { 0.15 } else { 0.85 };
        }
        if facing.z == 0 {
            z = p.z as f64 + if facing.x < 0 { 0.15 } else { 0.85 };
        }
        self.lv.events.push(crate::level::Event::Throw { pos: DVec3::new(x, y, z), vel: DVec3::new(0.075 * o.x as f64, 0.025, 0.075 * o.z as f64), stack: s });
    }

    // ---------------- 蒸馏塔 ----------------

    /// DistillationTowerLogic.tickServer。
    pub(crate) fn distill_tick(&mut self, m: IVec3, id: BlockId) {
        let rs = self.mb_rs_enabled(m, id, &[DT_REDSTONE]);
        let mut update = false;
        let mut active = false;
        if self.tech(m).v[0] != 0 {
            self.tech(m).v[0] = 0;
            update = true;
        }
        if rs {
            let t = self.tech(m);
            let f = t.tanks[0].stack();
            if t.energy > 0
                && t.procs.is_empty()
                && f.amount > 0
                && let Some(r) = recipe::distill(f)
            {
                let rec = &DISTILL[r];
                if f.amount >= rec.input.amount && t.energy >= (rec.energy / rec.time.max(1)) as i64 {
                    let mut p = Proc::in_machine(r as i32, Vec::new());
                    p.tanks = vec![0];
                    t.procs.push(p);
                    update = true;
                }
            }
            if !self.tech(m).procs.is_empty() && self.distill_process(m, id) {
                active = true;
                update = true;
            }
        }
        if active {
            self.tech(m).v[0] = 1;
        }
        let be = self.entity(m);
        if let Some(t) = be.tech.as_mut() {
            // 满桶倒进原料罐
            if be.items[0].is_some() && t.tanks[0].amount < DT_TANK {
                update |= drain_container(&mut t.tanks[0], DT_TANK, &mut be.items, 0, 1, |f| recipe::distill(Fs::new(f, 1)).is_some());
            }
            // 空桶从产物罐里装：从最后一种往前试
            if multi_total(&t.tanks, 1) > 0 && be.items[2].is_some() {
                for i in (1..t.tanks.len()).rev() {
                    let mut tk = t.tanks[i];
                    if tk.amount > 0 && fluid::fill_container(&mut tk, &mut be.items, 2, 3) {
                        t.tanks[i] = tk;
                        if tk.amount <= 0 {
                            t.tanks.remove(i);
                        }
                        update = true;
                        break;
                    }
                }
            }
        }
        // 往 Fluid_OUT 外面推：每种液体各最多 100（原版只在原料罐不空时推）
        let t = self.tech(m);
        if multi_total(&t.tanks, 1) > 0 && !t.tanks[0].is_empty() {
            let outs: Vec<Fs> = t.tanks[1..].iter().map(|x| x.stack()).collect();
            let mut drained = Vec::new();
            for f in outs {
                let got = self.ip_push(m, id, DT_FLUID_OUT, f, 100);
                if got > 0 {
                    drained.push(Fs::new(f.fluid, got));
                }
            }
            if !drained.is_empty() {
                let t = self.tech(m);
                for f in drained {
                    multi_drain(&mut t.tanks, 1, f);
                }
                update = true;
            }
        }
        if update {
            self.lv.mark(m);
        }
    }

    /// 走一刻（MultiblockProcessor.tickServer，队列只有一条）。返回有没有在干活。
    fn distill_process(&mut self, m: IVec3, id: BlockId) -> bool {
        let p = self.tech(m).procs[0].clone();
        let Some(rec) = DISTILL.get(p.r as usize) else {
            self.tech(m).procs.clear();
            return false;
        };
        let per = rec.energy / rec.time.max(1);
        // canProcess：电够、产物罐装得下（每种都要整份，加起来也要装得下）
        let t = self.tech(m);
        let room = DT_TANK - multi_total(&t.tanks, 1);
        let sum: i32 = rec.out.iter().map(|f| f.amount).sum();
        if self.mb_extract(m, per, true) != per || rec.out.iter().any(|f| f.amount > room) || sum > room {
            return false;
        }
        self.mb_extract(m, per, false);
        let t = self.tech(m);
        t.procs[0].tick += 1;
        if t.procs[0].tick < rec.time.max(1) {
            return true;
        }
        t.procs.clear();
        // processFinish：副产物、产物液体、扣原料
        let mut items = Vec::new();
        for &(s, c) in &rec.by {
            if self.lv.float() <= c {
                items.push(s);
            }
        }
        let t = self.tech(m);
        for f in &rec.out {
            multi_fill(&mut t.tanks, 1, DT_TANK, *f, true);
        }
        if rec.input.kind_ok(t.tanks[0].fluid) {
            t.tanks[0].drain(rec.input.amount, true);
        }
        for s in items {
            self.ip_output_item(m, id, DT_ITEM_OUT, s);
        }
        true
    }

    /// 原料口（fillOnly，只收有配方的液体）。
    pub(crate) fn distill_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        if recipe::distill(f).is_none() {
            return 0;
        }
        let got = self.tech(m).tanks[0].fill(f, DT_TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }

    // ---------------- 焦化装置 ----------------

    /// CokerUnitLogic.tickServer。
    pub(crate) fn coker_tick(&mut self, m: IVec3, id: BlockId) {
        let rs = self.mb_rs_enabled(m, id, &[CK_REDSTONE]);
        let mut update = false;
        let mut ch = {
            let t = self.tech(m);
            [Chamber::load(&t.ext, 0), Chamber::load(&t.ext, 1)]
        };
        let before = ch;
        if rs {
            let input = self.lv.entities[&m].items[0];
            let fin = self.tech(m).tanks[0].stack();
            if let Some(s) = input
                && fin.amount > 0
                && let Some(r) = recipe::coking(&s, fin)
            {
                let rec = &COKING[r];
                let need = rec.input.count as i32;
                for c in ch.iter_mut() {
                    match c.stage {
                        // setRecipe
                        Stage::Standby => {
                            c.recipe = Some(r);
                            update = true;
                            break;
                        }
                        // addStack：一次加一份
                        Stage::Processing if c.recipe.is_some_and(|cr| COKING[cr].input.test(&s)) => {
                            let cr = &COKING[c.recipe.unwrap()];
                            let n = cr.input.count as i32;
                            let accepted = (CK_CHAMBER_CAP * n - c.total() * n).min(need);
                            if accepted >= need {
                                c.input += 1;
                                let be = self.entity(m);
                                be.items[0] = s.with(s.count - need.min(s.count as i32) as u8);
                                update = true;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            for i in 0..2 {
                update |= self.chamber_tick(m, id, &mut ch[i], i);
            }
        }
        if ch != before {
            let t = self.tech(m);
            ch[0].store(&mut t.ext, 0);
            ch[1].store(&mut t.ext, 1);
        }
        let be = self.entity(m);
        if let Some(t) = be.tech.as_mut() {
            if be.items[1].is_some() && t.tanks[0].amount < CK_BUFFER {
                update |= drain_container(&mut t.tanks[0], CK_BUFFER, &mut be.items, 1, 2, |_| true);
            }
            if t.tanks[1].amount > 0 && be.items[3].is_some() {
                update |= fluid::fill_container(&mut t.tanks[1], &mut be.items, 3, 4);
            }
        }
        let out = self.tech(m).tanks[1].stack();
        if out.amount > 0 {
            let got = self.ip_push(m, id, CK_FLUID_OUT, out, 250);
            if got > 0 {
                self.tech(m).tanks[1].drain(got, true);
                update = true;
            }
        }
        if update {
            self.lv.mark(m);
        }
    }

    /// CokingChamber.tick。返回要不要同步。
    fn chamber_tick(&mut self, m: IVec3, id: BlockId, c: &mut Chamber, i: usize) -> bool {
        let Some(r) = c.recipe else {
            let changed = c.stage != Stage::Standby;
            c.stage = Stage::Standby;
            return changed;
        };
        let rec = &COKING[r];
        let tank = 2 + i;
        match c.stage {
            Stage::Standby => {
                c.stage = Stage::Processing;
                true
            }
            Stage::Processing => {
                let t = self.tech(m);
                if c.input > 0 && CK_CHAMBER_TANK - t.tanks[tank].amount >= rec.fluid_out.amount {
                    let per = rec.energy / rec.time.max(1);
                    if t.energy >= per as i64 {
                        self.mb_extract(m, per, false);
                        c.timer += 1;
                        if c.timer >= rec.time * rec.input.count as i32 {
                            c.timer = 0;
                            self.tech(m).tanks[tank].fill(rec.fluid_out, CK_CHAMBER_TANK, true);
                            c.input -= 1;
                            c.output += 1;
                            if c.input <= 0 {
                                c.stage = Stage::DrainResidue;
                            }
                        }
                        return true;
                    }
                }
                false
            }
            Stage::DrainResidue => {
                let t = self.tech(m);
                if t.tanks[tank].amount > 0 {
                    let drained = t.tanks[tank].drain(25, false);
                    let accepted = t.tanks[1].clone().fill(drained, CK_BUFFER, false);
                    if accepted > 0 {
                        let n = drained.amount.min(accepted);
                        t.tanks[tank].drain(n, true);
                        t.tanks[1].fill(drained.with(n), CK_BUFFER, true);
                        return true;
                    }
                    false
                } else {
                    c.stage = Stage::Flooding;
                    true
                }
            }
            Stage::Flooding => {
                c.timer += 1;
                if c.timer >= 2 {
                    c.timer = 0;
                    let need = rec.fluid_in.amount;
                    let max = c.total() * need;
                    let t = self.tech(m);
                    if t.tanks[tank].amount < max {
                        let got = t.tanks[0].drain(need, false);
                        if got.amount >= need {
                            t.tanks[0].drain(need, true);
                            t.tanks[tank].fill(got, CK_CHAMBER_TANK, true);
                        }
                    } else {
                        c.stage = Stage::Dumping;
                        return true;
                    }
                }
                false
            }
            Stage::Dumping => {
                let mut update = false;
                c.timer += 1;
                if c.timer >= 5 {
                    c.timer = 0;
                    if c.output > 0 {
                        if let Some(q) = self.mb_abs(m, id, CK_CHAMBER_OUT[i]) {
                            let pos = q.as_dvec3() + DVec3::new(0.5, -0.5, 0.5);
                            self.lv.events.push(crate::level::Event::Throw { pos, vel: DVec3::ZERO, stack: rec.out });
                        }
                        c.output -= 1;
                        update = true;
                    }
                }
                // 冲洗用的液体直接没了
                let t = self.tech(m);
                if t.tanks[tank].amount > 0 {
                    t.tanks[tank].drain(25, true);
                    update = true;
                }
                if c.output <= 0 && t.tanks[tank].is_empty() {
                    c.recipe = None;
                    c.stage = Stage::Standby;
                    update = true;
                }
                update
            }
        }
    }

    // ---------------- 加氢处理器 ----------------

    /// HydroTreaterLogic.tickServer。
    pub(crate) fn hydro_tick(&mut self, m: IVec3, id: BlockId) {
        let rs = self.mb_rs_enabled(m, id, &[HT_REDSTONE]);
        let mut update = false;
        if self.tech(m).v[0] != 0 {
            self.tech(m).v[0] = 0;
            update = true;
        }
        if rs {
            let t = self.tech(m);
            let (a, b) = (t.tanks[0].stack(), t.tanks[1].stack());
            if t.energy > 0
                && t.procs.is_empty()
                && (a.amount > 0 || b.amount > 0)
                && let Some(r) = recipe::hydro(a, b)
            {
                let rec = &HYDRO[r];
                if t.energy >= (rec.energy / rec.time.max(1)) as i64 && a.amount >= rec.input.amount && rec.second.as_ref().is_none_or(|s| b.amount >= s.amount) {
                    let mut p = Proc::in_machine(r as i32, Vec::new());
                    p.tanks = if rec.second.is_some() { vec![0, 1] } else { vec![0] };
                    t.procs.push(p);
                    update = true;
                }
            }
        }
        // 原版加工不管红石（tickServer 在 isEnabled 外面）
        if !self.tech(m).procs.is_empty() && self.hydro_process(m, id) {
            self.tech(m).v[0] = 1;
            update = true;
        }
        let out = self.tech(m).tanks[2].stack();
        if out.amount > 0 {
            let got = self.ip_push(m, id, HT_FLUID_OUT, out, 1000);
            if got > 0 {
                self.tech(m).tanks[2].drain(got, true);
                update = true;
            }
        }
        if update {
            self.lv.mark(m);
        }
    }

    fn hydro_process(&mut self, m: IVec3, id: BlockId) -> bool {
        let p = self.tech(m).procs[0].clone();
        let Some(rec) = HYDRO.get(p.r as usize) else {
            self.tech(m).procs.clear();
            return false;
        };
        let per = rec.energy / rec.time.max(1);
        let t = self.tech(m);
        let fits = t.tanks[2].clone().fill(rec.out, HT_TANK, false) == rec.out.amount && HT_TANK >= t.tanks[2].amount + rec.out.amount;
        if self.mb_extract(m, per, true) != per || !fits {
            return false;
        }
        self.mb_extract(m, per, false);
        let t = self.tech(m);
        t.procs[0].tick += 1;
        if t.procs[0].tick < rec.time.max(1) {
            return true;
        }
        t.procs.clear();
        t.tanks[2].fill(rec.out, HT_TANK, true);
        t.tanks[0].drain(rec.input.amount, true);
        if let Some(s) = &rec.second {
            t.tanks[1].drain(s.amount, true);
        }
        if let Some((s, c)) = rec.item
            && self.lv.float() <= c
        {
            self.ip_output_item(m, id, HT_ITEM_OUT, s);
        }
        true
    }

    /// 主 / 副原料口（fillOnly，只收有配方的液体）。
    pub(crate) fn hydro_fill(&mut self, m: IVec3, tank: usize, f: Fs, exec: bool) -> i32 {
        if f.is_empty() || !recipe::hydro_accepts(f.fluid, tank == 1) {
            return 0;
        }
        let got = self.tech(m).tanks[tank].fill(f, HT_TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }

    // ---------------- 储油罐 ----------------

    /// OilTankLogic.tickServer。
    pub(crate) fn oiltank_tick(&mut self, m: IVec3, id: BlockId) {
        let v0 = self.tech(m).v[0];
        let st = |i: usize| ot_port_out(v0, i);
        let mut balancing = false;
        // A、C 一进一出：和 A 外面那个储油罐拉平；B、D 同理
        if st(2) != st(4) {
            balancing |= self.oiltank_equalize(m, id, 2);
        }
        if st(3) != st(5) {
            balancing |= self.oiltank_equalize(m, id, 3);
        }
        if self.mb_rs_enabled(m, id, &OT_REDSTONE) && self.tech(m).tanks[0].amount > 0 {
            for port in 0..6 {
                let tk = self.tech(m).tanks[0];
                if tk.amount == 0 {
                    break;
                }
                if (!balancing && st(port)) || (balancing && port == 1) {
                    let got = self.ip_push(m, id, OT_PORTS[port], tk.stack(), 432);
                    if got > 0 {
                        self.tech(m).tanks[0].drain(got, true);
                        self.lv.mark(m);
                    }
                }
            }
        }
    }

    /// State.equalize：差一半（最多 10000）往少的那边挪。
    fn oiltank_equalize(&mut self, m: IVec3, id: BlockId, port: usize) -> bool {
        let (at, face) = OT_PORTS[port];
        let (Some(q), Some(d)) = (self.mb_abs(m, id, at), self.mb_dir(m, id, face)) else { return false };
        let q = q + crate::place::vec(d);
        let oid = self.get(q);
        if super::machine::mb_of(oid) != Some(Mb::OilTank) {
            return false;
        }
        let Some((om, _)) = self.mb_master(q, oid) else { return false };
        if om == m {
            return false;
        }
        self.mb_prepare(om, Mb::OilTank);
        let (mine, other) = (self.tech(m).tanks[0], self.tech(om).tanks[0]);
        let diff = other.amount - mine.amount;
        let amount = (diff.abs() / 2).min(10000);
        let (src, dst) = if diff <= -1 {
            (m, om)
        } else if diff >= 1 {
            (om, m)
        } else {
            return false;
        };
        let f = self.tech(src).tanks[0];
        let fs = Fs::new(f.fluid, amount);
        let accepted = self.tech(dst).tanks[0].clone().fill(fs, OT_TANK, false);
        if accepted <= 0 {
            return false;
        }
        self.tech(dst).tanks[0].fill(fs.with(accepted), OT_TANK, true);
        self.tech(src).tanks[0].drain(accepted, true);
        self.lv.mark(src);
        self.lv.mark(dst);
        true
    }

    /// 储油罐的哪个口（任何一面都算）。
    pub(crate) fn oiltank_port(here: IVec3) -> Option<usize> {
        OT_PORTS.iter().position(|p| p.0 == here)
    }

    /// 右键：锤子敲可调口换方向；拿桶舀、倒。
    pub(crate) fn oiltank_click(&mut self, m: IVec3, here: IVec3, h: &mut Hand) -> Did {
        if h.held.is_some_and(|s| s.name() == "hammer")
            && let Some(i) = Self::oiltank_port(here).filter(|&i| i >= 2)
        {
            self.tech(m).v[0] ^= 1 << (i - 2);
            self.lv.mark(m);
            return Did::Done;
        }
        let t = self.tech(m);
        let gas = h.held.and_then(|s| fluid::bucket_fluid(s.id)).is_some_and(lighter_than_air);
        if !gas && fluid::bucket_use(&mut t.tanks[0], OT_TANK, h, true, true) {
            self.lv.mark(m);
            return Did::Done;
        }
        Did::Pass
    }

    pub(crate) fn oiltank_fill(&mut self, m: IVec3, f: Fs, exec: bool) -> i32 {
        if f.is_empty() || lighter_than_air(f.fluid) {
            return 0;
        }
        let got = self.tech(m).tanks[0].fill(f, OT_TANK, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }
}

/// 焦化装置比较器（Redstone_IN）：原料格的数量。
pub fn coker_comparator(items: &[crate::item::Slot]) -> u8 {
    items.first().copied().flatten().map_or(0, |s| ((s.count as f32 / crate::item::max_stack(s.id).min(64) as f32 * 15.0).floor() as i32).clamp(0, 15) as u8)
}
