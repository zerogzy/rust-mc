//! 机器接口（MachineInterfaceBlockEntity + MachineInterfaceHandler + 各机器的 mifHandler）。
//!
//! 朝 facing 那面贴着多方块机器的红石口（registerAtBlockPos(REDSTONE_POS)）。每刻按设置读机器的状态，
//! 结果按颜色从捆绑接线器送出去；捆绑网里“输入颜色”那一路的强度从背面当强红石信号给出去。
//! tech.v[2] = 输入颜色，v[3] = 那一路的强度，v[4] = 贴着的机器（MACHINES 的下标 + 1，0 = 没有）；
//! ext[0..16] = 16 路输出，ext[16..] = 设置（每条 check | option << 8 | color << 16）。

use glam::IVec3;
use world::BlockId;
use world::blocks::{opposite, reg};

use super::machine::{Mb, mb_of};
use super::{Tk, tk};
use crate::place::{Edits, facing_of, vec};

/// 一项检测（MachineCheckImplementation 的 key）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Active,
    ItemIn,
    ItemOut,
    FluidIn,
    FluidOut,
    Energy,
    Additives,
    Slag,
    Electrodes,
    MixerTank,
    TankLeft,
    TankRight,
    AsmTank(u8),
    Blade,
}

impl Check {
    /// 翻译键里那段（getName：key 的路径，/ 换成 .）。
    pub fn key(self) -> String {
        match self {
            Check::Active => "basic.active".into(),
            Check::ItemIn => "basic.item_input".into(),
            Check::ItemOut => "basic.item_output".into(),
            Check::FluidIn => "basic.fluid_input".into(),
            Check::FluidOut => "basic.fluid_output".into(),
            Check::Energy => "basic.energy_storage".into(),
            Check::Additives => "arc_furnace.additives".into(),
            Check::Slag => "arc_furnace.slag".into(),
            Check::Electrodes => "arc_furnace.electrodes".into(),
            Check::MixerTank => "mixer.tank".into(),
            Check::TankLeft => "refinery.tank_left".into(),
            Check::TankRight => "refinery.tank_right".into(),
            Check::AsmTank(i) => format!("assembler.tank_{i}"),
            Check::Blade => "sawmill.blade".into(),
        }
    }

    /// 选项（BASIC_ACTIVE：是 / 否；其余 buildComparativeConditions）。
    pub fn options(self) -> &'static [&'static str] {
        match self {
            Check::Active => &["yes", "no"],
            _ => &["comparator", "empty", "quarter", "half", "three_quarter", "full"],
        }
    }
}

/// 有机器接口的机器（按 mifHandler 的顺序列检测）。
pub const MACHINES: [(Mb, &[Check]); 13] = [
    (Mb::Crusher, &[Check::Active, Check::ItemIn, Check::Energy]),
    (Mb::MetalPress, &[Check::Active, Check::ItemIn, Check::Energy]),
    (Mb::Sawmill, &[Check::Active, Check::ItemIn, Check::Energy, Check::Blade]),
    (Mb::Squeezer, &[Check::Active, Check::ItemIn, Check::ItemOut, Check::FluidOut, Check::Energy]),
    (Mb::Fermenter, &[Check::Active, Check::ItemIn, Check::ItemOut, Check::FluidOut, Check::Energy]),
    (Mb::Refinery, &[Check::Active, Check::TankLeft, Check::TankRight, Check::FluidOut, Check::Energy]),
    (Mb::Mixer, &[Check::Active, Check::ItemIn, Check::MixerTank, Check::Energy]),
    (Mb::Bottling, &[Check::Active, Check::FluidIn, Check::Energy]),
    (Mb::ArcFurnace, &[Check::Active, Check::ItemIn, Check::Additives, Check::ItemOut, Check::Slag, Check::Energy, Check::Electrodes]),
    (Mb::Assembler, &[Check::ItemIn, Check::AsmTank(0), Check::AsmTank(1), Check::AsmTank(2), Check::ItemOut, Check::Energy]),
    (Mb::AutoWorkbench, &[Check::Active, Check::ItemIn, Check::Energy]),
    (Mb::DieselGenerator, &[Check::Active, Check::FluidIn]),
    (Mb::Excavator, &[Check::Active]),
];

/// v[4] 存的那台机器的检测列表。
pub fn checks(code: i32) -> &'static [Check] {
    if code > 0 { MACHINES.get(code as usize - 1).map_or(&[], |m| m.1) } else { &[] }
}

/// 一条设置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub check: usize,
    pub option: usize,
    pub color: usize,
}

impl Config {
    pub fn pack(self) -> i32 {
        (self.check as i32 & 0xFF) | (self.option as i32 & 0xFF) << 8 | (self.color as i32 & 0xF) << 16
    }
    pub fn unpack(x: i32) -> Self {
        Config { check: (x & 0xFF) as usize, option: (x >> 8 & 0xFF) as usize, color: (x >> 16 & 0xF) as usize }
    }
}

pub const OUTS: usize = 16;

/// 方块实体里存的设置。
pub fn configs(ext: &[i32]) -> Vec<Config> {
    ext.iter().skip(OUTS).map(|&x| Config::unpack(x)).collect()
}

/// CheckOption 的值。
fn option_value(check: Check, option: usize, active: bool, fill: f32) -> i32 {
    if check == Check::Active {
        return match option {
            0 => if active { 15 } else { 0 },
            _ => if active { 0 } else { 15 },
        };
    }
    let yes = |b: bool| if b { 15 } else { 0 };
    match option {
        0 => (fill.max(0.0) * 15.0).ceil() as i32,
        1 => yes(fill <= 0.0),
        2 => yes(fill > 0.25),
        3 => yes(fill > 0.5),
        4 => yes(fill > 0.75),
        _ => yes(fill >= 1.0),
    }
}

/// getInventoryFill：每格 数量 / min(格子上限, 堆叠上限) 的平均（这几台机器的格子上限都是 64）。
fn inv_fill(items: &[Option<crate::item::Stack>]) -> f32 {
    if items.is_empty() {
        return f32::NAN;
    }
    let f: f32 = items.iter().flatten().map(|s| s.count as f32 / crate::item::max_stack(s.id).clamp(1, 64) as f32).sum();
    f / items.len() as f32
}

/// getTankFill。
fn tank_fill(tanks: &[(i32, i32)]) -> f32 {
    let f: f32 = tanks.iter().filter(|t| t.0 > 0).map(|&(a, c)| a as f32 / c as f32).sum();
    f / tanks.len() as f32
}

impl Edits<'_> {
    /// 贴着的机器：(主方块, 种类, MACHINES 下标)。只认红石口那一格（registerAtBlockPos）。
    fn mif_machine(&self, p: IVec3, id: BlockId) -> Option<(IVec3, BlockId, Mb, usize)> {
        let q = p + vec(facing_of(id));
        let qid = self.get(q);
        let k = mb_of(qid)?;
        let i = MACHINES.iter().position(|m| m.0 == k)?;
        let (m, here) = self.mb_master(q, qid)?;
        k.rs_ports().contains(&here).then_some((m, self.get(m), k, i))
    }

    /// 机器那一项现在的读数（active, fill）。
    fn mif_read(&self, m: IVec3, mid: BlockId, k: Mb, c: Check) -> (bool, f32) {
        let Some(be) = self.lv.entities.get(&m) else { return (false, 0.0) };
        let t = be.tech.as_ref();
        let v = t.map_or([0; 8], |t| t.v);
        let items = &be.items[..];
        let range = |a: usize, b: usize| inv_fill(items.get(a..b.min(items.len())).unwrap_or(&[]));
        let tank = |i: usize| {
            let cap = k.tanks().get(i).copied().unwrap_or(1).max(1);
            tank_fill(&[(t.and_then(|t| t.tanks.get(i)).map_or(0, |x| x.amount), cap)])
        };
        let durability = |s: &Option<crate::item::Stack>| s.clone().map_or(0.0, |s| 1.0 - s.damage as f32 / s.durability().max(1) as f32);
        let fill = match c {
            Check::Active => return (if k == Mb::Sawmill { v[0] == 3 } else { v[0] != 0 }, 0.0),
            Check::Energy => {
                let cap = k.energy().map_or(1, |e| e.1).max(1);
                t.map_or(0, |t| t.energy) as f32 / cap as f32
            }
            Check::ItemIn => match k {
                // getQueueFill(true)：每个加工 = 最后一格非空的 数量 / 堆叠上限，除以格数（原版就是赋值不是累加）
                Mb::Crusher => {
                    let procs = t.map_or(&[][..], |t| &t.procs[..]);
                    procs
                        .iter()
                        .map(|p| {
                            let f = p.items.iter().rev().find(|s| s.count > 0).map_or(0.0, |s| s.count as f32 / crate::item::max_stack(s.id).max(1) as f32);
                            if p.items.is_empty() { 1.0 } else { f / p.items.len() as f32 }
                        })
                        .sum::<f32>()
                        / 2048.0
                }
                // getQueueFill(false)：队列长 / 3
                Mb::MetalPress => t.map_or(0, |t| t.procs.len()) as f32 / 3.0,
                Mb::Sawmill => t.map_or(0, |t| t.procs.len()) as f32 / 6.0,
                Mb::Squeezer | Mb::Fermenter | Mb::Mixer => range(0, 8),
                Mb::ArcFurnace => range(0, 12),
                Mb::Assembler => range(0, 21),
                Mb::AutoWorkbench => range(1, 17),
                _ => 0.0,
            },
            Check::ItemOut => match k {
                Mb::Squeezer | Mb::Fermenter => range(8, 9),
                Mb::ArcFurnace => range(16, 22),
                // 装配机：前面 (1,1,-1) 那格的物品栏（没有 = 0）
                Mb::Assembler => self
                    .mb_abs(m, mid, IVec3::new(1, 1, -1))
                    .and_then(|q| self.lv.entities.get(&q))
                    .filter(|b| !b.items.is_empty())
                    .map_or(0.0, |b| inv_fill(&b.items)),
                _ => 0.0,
            },
            Check::Additives => range(12, 16),
            Check::Slag => range(22, 23),
            Check::Electrodes => (23..26).map(|i| durability(&items.get(i).cloned().flatten())).fold(f32::INFINITY, f32::min),
            Check::Blade => durability(&items.first().cloned().flatten()),
            Check::FluidIn => tank(0),
            Check::FluidOut => tank(if k == Mb::Refinery { 2 } else { 0 }),
            Check::TankLeft => tank(0),
            Check::TankRight => tank(1),
            Check::AsmTank(i) => tank(i as usize),
            // MultiFluidTank：每种液体算一格满的，再加一格空的
            Check::MixerTank => {
                let n = t.map_or(0, |t| t.tanks.iter().filter(|x| x.amount > 0).count());
                n as f32 / (n + 1) as f32
            }
        };
        (false, fill)
    }

    /// tickServer：有机器就算 16 路输出（变了让贴着的捆绑接线器重算）；机器没了清掉设置。
    pub(crate) fn mif_tick(&mut self, p: IVec3, id: BlockId) {
        let mach = self.mif_machine(p, id);
        let code = mach.map_or(0, |m| m.3 as i32 + 1);
        if self.tech(p).v[4] != code {
            self.tech(p).v[4] = code;
            self.lv.mark(p);
        }
        let t = self.tech(p);
        if t.ext.len() < OUTS {
            t.ext.resize(OUTS, 0);
        }
        let Some((m, mid, k, i)) = mach else {
            if t.ext.len() > OUTS {
                t.ext.truncate(OUTS);
                self.lv.mark(p);
            }
            return;
        };
        let list = MACHINES[i].1;
        let mut outs = [0i32; OUTS];
        for c in configs(&t.ext) {
            // getValue：选的检测、选项越界 = 0；同色后面的盖前面的
            let val = match list.get(c.check).filter(|ch| c.option < ch.options().len()) {
                Some(&ch) => {
                    let (active, fill) = self.mif_read(m, mid, k, ch);
                    option_value(ch, c.option, active, fill)
                }
                None => 0,
            };
            outs[c.color] = val;
        }
        let t = self.tech(p);
        if t.ext[..OUTS] != outs {
            t.ext[..OUTS].copy_from_slice(&outs);
            for d in 0..6 {
                self.rs_refresh(p + vec(d));
            }
        }
    }

    /// RedstoneBundleConnection.updateInput。
    pub(crate) fn mif_bundle(&self, p: IVec3) -> [u8; 16] {
        let e = self.tech_ref(p).map_or(&[][..], |t| &t.ext[..]);
        std::array::from_fn(|i| e.get(i).copied().unwrap_or(0).clamp(0, 255) as u8)
    }

    /// RedstoneBundleConnection.onChange：输入颜色那一路变了，背面的强信号跟着变。
    pub fn mif_change(&mut self, p: IVec3, values: [u8; 16]) {
        let v = &mut self.tech(p).v;
        let now = values[v[2].clamp(0, 15) as usize] as i32;
        if v[3] != now {
            v[3] = now;
            let back = p + vec(opposite(facing_of(self.get(p))));
            self.lv.mark(p);
            for d in 0..6 {
                self.lv.mark(p + vec(d));
                self.lv.mark(back + vec(d));
            }
        }
    }

    /// 界面（receiveMessageFromClient）：改 / 加第 idx 条设置（None = 删掉）。
    pub fn mif_config(&mut self, p: IVec3, idx: usize, c: Option<Config>) {
        if tk(self.get(p)) != Tk::MachineInterface {
            return;
        }
        let t = self.tech(p);
        if t.ext.len() < OUTS {
            t.ext.resize(OUTS, 0);
        }
        let n = t.ext.len() - OUTS;
        match c {
            Some(c) if idx >= n => t.ext.push(c.pack()),
            Some(c) => t.ext[OUTS + idx] = c.pack(),
            None if idx < n => {
                t.ext.remove(OUTS + idx);
            }
            None => {}
        }
        self.lv.mark(p);
    }

    /// 界面：换输入颜色。
    pub fn mif_input_color(&mut self, p: IVec3, color: usize) {
        if tk(self.get(p)) == Tk::MachineInterface {
            self.tech(p).v[2] = color.min(15) as i32;
            self.lv.mark(p);
        }
    }
}

/// 红石输出（getStrongRSOutput = getWeakRSOutput）：只从背面。
pub(crate) fn signal(id: BlockId, v3: i32, d: usize) -> u8 {
    if d == opposite(facing_of(id)) { v3.clamp(0, 15) as u8 } else { 0 }
}

/// 这个方块是不是机器接口（给界面用）。
pub fn is_mif(id: BlockId) -> bool {
    reg().block(id).name == "machine_interface"
}
