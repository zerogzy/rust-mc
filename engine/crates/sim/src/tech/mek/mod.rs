//! 通用机械 + 通用机械发电机（Mekanism 10.7）。用户 2026-12-21 只留：终极能量立方、终极液体储罐、
//! 终极通用线缆 / 机械管道 / 物流管道、太阳能发电机（防辐射服是普通物品）。
//!
//! 照原版框架：每台机器 = TileEntityMekanism + 组件（面配置 TileComponentConfig、自动输出 TileComponentEjector、
//! 红石控制）。状态挂在 `Tech::mek`；格子用方块实体的 items。
//! 电以焦耳存（原版 long），FE 口按 feConversionRate = 2.5 换算。
//! 线缆 / 管道网络在 net.rs；物流管道在 logistic.rs；能量立方 / 液体储罐在 storage.rs；太阳能在 generator.rs。

pub mod io;
pub mod generator;
pub mod net;
pub mod storage;
pub mod logistic;

use glam::IVec3;
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::reg;

use crate::place::Edits;

/// GeneralConfig.forgeConversionRate：1 FE = 2.5 J。
pub const FE_RATE: f64 = 2.5;
/// GeneralConfig.blockDeactivationDelay：3 秒。
pub const DEACTIVATE: i32 = 60;
/// GeneralConfig.fluidAutoEjectRate。
pub const FLUID_EJECT: i32 = 1024;

/// BaseTier。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tier {
    Basic,
    Advanced,
    Elite,
    Ultimate,
    Creative,
}

impl Tier {
    pub fn of(prefix: &str) -> Option<Tier> {
        Some(match prefix {
            "basic" => Tier::Basic,
            "advanced" => Tier::Advanced,
            "elite" => Tier::Elite,
            "ultimate" => Tier::Ultimate,
            "creative" => Tier::Creative,
            _ => return None,
        })
    }

    pub fn i(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        ["basic", "advanced", "elite", "ultimate", "creative"][self as usize]
    }
}

/// 通用机械的方块是哪一种。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 能量立方。
    Cube(Tier),
    /// 流体储罐。
    FluidTank(Tier),
    /// 通用线缆、机械管道。
    Cable(Tier),
    Pipe(Tier),
    /// 太阳能发电机（generator.rs）。
    Solar,
    /// 物流管道（logistic.rs）。
    Transporter(Tier),
}

/// 方块名 → 种类。
pub fn kind_named(name: &str) -> Option<Kind> {
    if name == "solar_generator" {
        return Some(Kind::Solar);
    }
    let (pre, rest) = name.split_once('_')?;
    let t = Tier::of(pre)?;
    Some(match rest {
        "energy_cube" => Kind::Cube(t),
        "fluid_tank" => Kind::FluidTank(t),
        "universal_cable" if t != Tier::Creative => Kind::Cable(t),
        "mechanical_pipe" if t != Tier::Creative => Kind::Pipe(t),
        "logistical_transporter" if t != Tier::Creative => Kind::Transporter(t),
        _ => return None,
    })
}

/// 这格是通用机械的方块：种类。
pub fn kind(id: BlockId) -> Option<Kind> {
    match super::tk(id) {
        super::Tk::Mek(k) => Some(k),
        _ => None,
    }
}

// ---------------- 面配置 ----------------

/// TransmissionType（GUI 里的顺序由各机器的 supported 列表定）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trans {
    Energy = 0,
    Fluid = 1,
    Chemical = 2,
    Item = 3,
    Heat = 4,
}

pub const TRANS: [Trans; 5] = [Trans::Energy, Trans::Fluid, Trans::Chemical, Trans::Item, Trans::Heat];

/// DataType（序号 = 原版 ordinal）。
pub mod dt {
    pub const NONE: u8 = 0;
    pub const INPUT: u8 = 1;
    pub const INPUT_1: u8 = 2;
    pub const INPUT_2: u8 = 3;
    pub const OUTPUT: u8 = 4;
    pub const OUTPUT_1: u8 = 5;
    pub const OUTPUT_2: u8 = 6;
    pub const INPUT_OUTPUT: u8 = 7;
    pub const ENERGY: u8 = 8;
    pub const EXTRA: u8 = 9;
    /// DataType.getColor（EnumColor 的 rgb）：灰、深红、深红、橙、深蓝、深蓝、深青、紫、深绿、黄。
    pub const COLOR: [u32; 10] = [0x7A7A7A, 0xC9071F, 0xC9071F, 0xFFA160, 0x366BD0, 0x366BD0, 0x00F3D0, 0xA460D9, 0x59C15F, 0xFFDD4F];
    pub const KEYS: [&str; 10] = ["none", "input", "input_1", "input_2", "output", "output_1", "output_2", "input_output", "energy", "extra"];
    /// DataType.canOutput。
    pub fn can_output(t: u8) -> bool {
        matches!(t, OUTPUT | OUTPUT_1 | OUTPUT_2 | INPUT_OUTPUT)
    }
}

/// RelativeSide：FRONT LEFT RIGHT BACK TOP BOTTOM。
pub mod rel {
    pub const FRONT: usize = 0;
    pub const LEFT: usize = 1;
    pub const RIGHT: usize = 2;
    pub const BACK: usize = 3;
    pub const TOP: usize = 4;
    pub const BOTTOM: usize = 5;
}

use crate::place::{DOWN, E, N, S, UP, W};

fn clockwise(d: usize) -> usize {
    match d {
        N => E,
        E => S,
        S => W,
        _ => N,
    }
}

fn counter_clockwise(d: usize) -> usize {
    match d {
        N => W,
        W => S,
        S => E,
        _ => N,
    }
}

/// RelativeSide.getDirection(facing)。
pub fn dir_of(facing: usize, r: usize) -> usize {
    let vertical = facing == UP || facing == DOWN;
    match r {
        rel::FRONT => facing,
        rel::BACK => world::blocks::opposite(facing),
        rel::LEFT => if vertical { E } else { clockwise(facing) },
        rel::RIGHT => if vertical { W } else { counter_clockwise(facing) },
        rel::TOP => match facing {
            DOWN => N,
            UP => S,
            _ => UP,
        },
        _ => match facing {
            DOWN => S,
            UP => N,
            _ => DOWN,
        },
    }
}

/// RelativeSide.fromDirections(facing, side)。
pub fn rel_of(facing: usize, side: usize) -> usize {
    (0..6).find(|&r| dir_of(facing, r) == side).unwrap_or(rel::FRONT)
}

/// 一种传输的面配置（ConfigInfo）：六个相对面各是什么、开没开自动输出。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cfg {
    pub sides: [u8; 6],
    #[serde(default)]
    pub eject: bool,
}

/// AttachedSideConfig.LightConfigInfo.create(output, extra, energy, ejecting)：其余面全是 INPUT。
pub const fn light(output: Option<usize>, extra: Option<usize>, energy: Option<usize>, eject: bool) -> Cfg {
    let mut sides = [dt::INPUT; 6];
    if let Some(o) = output {
        sides[o] = dt::OUTPUT;
    }
    if let Some(x) = extra {
        sides[x] = dt::EXTRA;
    }
    if let Some(e) = energy {
        sides[e] = dt::ENERGY;
    }
    Cfg { sides, eject }
}

/// 这一面这种数据能进、能出（ISlotInfo.canInput / canOutput），和它管的东西（格子 / 罐子下标）。
#[derive(Clone, Debug, Default)]
pub struct SlotInfo {
    pub input: bool,
    pub output: bool,
    pub slots: Vec<usize>,
}

/// RedstoneControl：DISABLED HIGH LOW PULSE。
pub const RS_DISABLED: u8 = 0;
pub const RS_HIGH: u8 = 1;
pub const RS_LOW: u8 = 2;
pub const RS_PULSE: u8 = 3;

/// 方块实体里通用机械的部分（TileEntityMekanism 的字段 + 各机器自己的）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mek {
    /// 电（焦耳）。
    #[serde(default)]
    pub energy: i64,
    /// 面配置：按 TRANS 的序号，没有的是 None。
    #[serde(default)]
    pub cfg: [Option<Cfg>; 5],
    /// 红石控制（RS_*）、现在有没有红石、上一刻有没有。
    #[serde(default)]
    pub rs: u8,
    #[serde(default)]
    pub powered: bool,
    #[serde(default)]
    pub powered_last: bool,
    /// 关机后还亮几刻（updateDelay）、现在算不算在干活（currentActive）。
    #[serde(default)]
    pub delay: i32,
    #[serde(default)]
    pub active: bool,
    /// 各机器自己的数（见各处说明）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub n: Vec<i64>,
    /// 这一刻收到多少电（lastEnergyTracker）。不存档。
    #[serde(skip)]
    pub received: i64,
    /// 显示用的比例（prevScale）。不存档。
    #[serde(skip)]
    pub scale: f32,
    /// 物流管道里走着的东西（和方块实体的 items 一一对应）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transit: Vec<logistic::Transit>,
}

impl Mek {
    pub fn cfg(&self, t: Trans) -> Option<&Cfg> {
        self.cfg[t as usize].as_ref()
    }

    pub fn n(&self, i: usize) -> i64 {
        self.n.get(i).copied().unwrap_or(0)
    }

    pub fn set_n(&mut self, i: usize, v: i64) {
        if self.n.len() <= i {
            self.n.resize(i + 1, 0);
        }
        self.n[i] = v;
    }
}

/// 这种方块支持哪些传输（AttributeSideConfig，顺序 = 界面上的顺序）。
pub fn transmissions(k: Kind) -> &'static [Trans] {
    match k {
        Kind::Cube(_) => &[Trans::Item, Trans::Energy],
        Kind::Solar => &generator::TRANS,
        _ => &[],
    }
}

/// 物品上带的默认面配置（ItemBlock* 的 SIDE_CONFIG）。
pub fn default_cfg(k: Kind, t: Trans) -> Cfg {
    if k == Kind::Solar {
        return generator::default_cfg(t);
    }
    // FRONT_OUT_NO_EJECT / FRONT_OUT_EJECT
    match (k, t) {
        (Kind::Cube(_), Trans::Energy) => light(Some(rel::FRONT), None, None, true),
        _ => light(Some(rel::FRONT), None, None, false),
    }
}

/// 这种传输的这种数据管哪些东西、能不能进出（ConfigInfo.addSlotInfo 的那些）。
pub fn slot_info(k: Kind, t: Trans, d: u8) -> Option<SlotInfo> {
    let si = |input: bool, output: bool, slots: &[usize]| Some(SlotInfo { input, output, slots: slots.to_vec() });
    match (k, t) {
        (Kind::Solar, _) => generator::slot_info(t, d),
        // setupIOConfig(ITEM, charge, discharge, FRONT, true)：充电格是 1，放电格是 0
        (Kind::Cube(_), Trans::Item) => match d {
            dt::INPUT => si(true, true, &[1]),
            dt::OUTPUT => si(true, true, &[0]),
            dt::INPUT_OUTPUT => si(true, true, &[1, 0]),
            _ => None,
        },
        // setupIOConfig(ENERGY, container, FRONT)
        (Kind::Cube(_), Trans::Energy) => match d {
            dt::INPUT => si(true, false, &[0]),
            dt::OUTPUT => si(false, true, &[0]),
            dt::INPUT_OUTPUT => si(true, true, &[0]),
            _ => None,
        },
        _ => None,
    }
}

/// ConfigInfo.getSupportedDataTypes（含 NONE，按 DataType 序）。
pub fn supported_types(k: Kind, t: Trans) -> Vec<u8> {
    (0..10u8).filter(|&d| d == dt::NONE || slot_info(k, t, d).is_some()).collect()
}

/// 方块实体里的格子数。
pub fn slots(k: Kind) -> usize {
    match k {
        Kind::Cube(_) | Kind::FluidTank(_) => 2,
        Kind::Solar => generator::SLOTS,
        _ => 0,
    }
}

/// 有红石控制（AttributeRedstone）。
pub fn supports_redstone(k: Kind) -> bool {
    matches!(k, Kind::Cube(_) | Kind::Solar)
}

/// 方块朝向（不带朝向的方块原版当北）。
pub fn facing(id: BlockId) -> usize {
    if reg().get(id, "facing").is_some() { crate::place::facing_of(id) } else { N }
}

/// MekanismUtils.redstoneLevelFromContents。
pub fn redstone_level(amount: f64, cap: f64) -> u8 {
    if amount <= 0.0 || cap <= 0.0 {
        return 0;
    }
    (1.0 + amount / cap * 14.0) as u8
}

/// MekanismUtils.getScale：显示的比例往目标靠。
pub fn scale_toward(prev: f32, target: f32, empty: bool, full: bool) -> f32 {
    let diff = (prev - target).abs();
    if diff > 0.01 {
        return (9.0 * prev + target) / 10.0;
    }
    if !empty && full && diff > 0.0 {
        return target;
    }
    if empty && prev < 0.01 {
        return 0.0;
    }
    prev
}

/// FE → J、J → FE（整数，往下取）。
pub fn fe_to_j(fe: i64) -> i64 {
    (fe as f64 * FE_RATE) as i64
}

pub fn j_to_fe(j: i64) -> i64 {
    (j as f64 / FE_RATE) as i64
}

/// 带电的物品（Capabilities.STRICT_ENERGY item）：(能存多少 J, 每刻进出多少 J)。
pub fn item_energy(name: &str) -> Option<(i64, i64)> {
    Some(match name {
        "energy_tablet" => (1_000_000, 4_000),
        "basic_energy_cube" => (4_000_000, 4_000),
        "advanced_energy_cube" => (16_000_000, 16_000),
        "elite_energy_cube" => (64_000_000, 64_000),
        "ultimate_energy_cube" => (256_000_000, 256_000),
        "creative_energy_cube" => (i64::MAX, i64::MAX),
        _ => return None,
    })
}

impl Edits<'_> {
    pub fn mek_ref(&self, p: IVec3) -> Option<&Mek> {
        self.tech_ref(p).and_then(|t| t.mek.as_deref())
    }

    /// 通用机械的状态（没有就按方块建：默认面配置）。
    pub fn mek(&mut self, p: IVec3) -> &mut Mek {
        let id = self.get(p);
        let t = self.tech(p);
        t.mek.get_or_insert_with(|| {
            let mut m = Mek::default();
            if let Some(k) = kind(id) {
                for &tr in transmissions(k) {
                    m.cfg[tr as usize] = Some(default_cfg(k, tr));
                }
            }
            Box::new(m)
        })
    }

    /// 这一面（世界方向）是哪种数据。
    pub fn mek_side(&self, p: IVec3, t: Trans, side: usize) -> Option<(Kind, u8)> {
        let id = self.get(p);
        let k = kind(id)?;
        if !transmissions(k).contains(&t) {
            return None;
        }
        let r = rel_of(facing(id), side);
        let d = self.mek_ref(p).and_then(|m| m.cfg(t)).map_or_else(|| default_cfg(k, t).sides[r], |c| c.sides[r]);
        Some((k, d))
    }

    /// TileComponentConfig.getSlotInfo(type, side)。
    pub fn mek_slot_info(&self, p: IVec3, t: Trans, side: usize) -> Option<SlotInfo> {
        let (k, d) = self.mek_side(p, t, side)?;
        slot_info(k, t, d)
    }

    /// isRedstoneActivated。
    pub fn mek_redstone_ok(&self, p: IVec3) -> bool {
        let Some(k) = kind(self.get(p)) else { return true };
        if !supports_redstone(k) {
            return true;
        }
        let Some(m) = self.mek_ref(p) else { return true };
        match m.rs {
            RS_HIGH => m.powered,
            RS_LOW => !m.powered,
            RS_PULSE => m.powered && !m.powered_last,
            _ => true,
        }
    }

    /// setActive：开马上亮，关要等 DEACTIVATE 刻（delay_ticks = 0 的方块马上灭）。
    pub fn mek_set_active(&mut self, p: IVec3, active: bool, delay_ticks: i32) {
        let id = self.get(p);
        if reg().get(id, "active").is_none() {
            self.mek(p).active = active;
            return;
        }
        let m = self.mek(p);
        if m.active == active {
            return;
        }
        m.active = active;
        let shown = crate::place::on(id, "active");
        if shown == active {
            return;
        }
        if active {
            self.set(p, crate::place::withb(id, "active", true));
        } else {
            let m = self.mek(p);
            let now = m.delay == 0;
            m.delay = delay_ticks;
            if now {
                self.set(p, crate::place::withb(id, "active", false));
            }
        }
    }

    /// 邻居变了：重看红石（updatePower）。
    pub(crate) fn mek_neighbor(&mut self, p: IVec3, id: BlockId) {
        let Some(k) = kind(id) else { return };
        if supports_redstone(k) {
            let pw = self.powered(p);
            let m = self.mek(p);
            m.powered = pw;
        }
        self.mek_net_touch(p);
    }

    /// TileEntityMekanism.tickServer 的公共部分（各机器的 onUpdateServer 前后）。
    fn mek_tick_pre(&mut self, p: IVec3, id: BlockId) {
        // 延迟熄灭
        let m = self.mek(p);
        if m.delay > 0 {
            m.delay -= 1;
            let (d, a) = (m.delay, m.active);
            if d == 0 && crate::place::on(id, "active") != a && reg().get(id, "active").is_some() {
                self.set(p, crate::place::withb(id, "active", a));
            }
        }
    }

    fn mek_tick_post(&mut self, p: IVec3, id: BlockId) {
        let Some(k) = kind(id) else { return };
        let m = self.mek(p);
        m.received = 0;
        if supports_redstone(k) {
            m.powered_last = m.powered;
        }
        let _ = id;
    }

    /// 方块走一刻。返回 false = 不用再走。
    pub(crate) fn mek_tick(&mut self, p: IVec3, id: BlockId, k: Kind) -> bool {
        if matches!(k, Kind::Cable(_) | Kind::Pipe(_) | Kind::Transporter(_)) {
            return self.transmitter_tick(p, id, k);
        }
        self.mek_tick_pre(p, id);
        match k {
            Kind::Cube(t) => self.cube_tick(p, id, t),
            Kind::FluidTank(t) => self.fluid_tank_tick(p, id, t),
            Kind::Solar => self.solar_tick(p, id),
            _ => {}
        }
        self.mek_tick_post(p, id);
        true
    }

    // ---------------- 能量口 ----------------

    /// 这一面能不能收 / 出电（EnergySlotInfo，按面配置）。
    pub fn mek_energy_side(&self, p: IVec3, side: usize) -> Option<(bool, bool)> {
        let k = kind(self.get(p))?;
        match k {
            Kind::Cable(_) => self.cable_energy_side(p, side),
            _ => self.mek_slot_info(p, Trans::Energy, side).map(|s| (s.input, s.output)),
        }
    }

    /// 能存多少电（J）。
    pub fn mek_max_energy(&self, p: IVec3) -> i64 {
        match kind(self.get(p)) {
            Some(Kind::Cube(t)) => storage::CUBE[t.i()].0,
            Some(Kind::Solar) => generator::SOLAR_CAP,
            _ => 0,
        }
    }

    /// IStrictEnergyHandler.insertEnergy（外部）：返回没收下的（J）。
    pub fn mek_insert_energy(&mut self, p: IVec3, side: usize, amount: i64, exec: bool) -> i64 {
        if amount <= 0 {
            return amount;
        }
        let Some(k) = kind(self.get(p)) else { return amount };
        if let Kind::Cable(_) = k {
            return self.cable_insert_energy(p, side, amount, exec);
        }
        if !self.mek_energy_side(p, side).is_some_and(|s| s.0) {
            return amount;
        }
        let cap = self.mek_max_energy(p);
        if matches!(k, Kind::Cube(Tier::Creative)) {
            return 0;
        }
        let m = self.mek(p);
        let n = amount.min((cap - m.energy).max(0));
        if exec && n > 0 {
            m.energy += n;
            m.received += n;
        }
        amount - n
    }

    /// IStrictEnergyHandler.extractEnergy（外部）：拿出来多少（J）。
    pub fn mek_extract_energy(&mut self, p: IVec3, side: usize, amount: i64, exec: bool) -> i64 {
        let Some(k) = kind(self.get(p)) else { return 0 };
        if !self.mek_energy_side(p, side).is_some_and(|s| s.1) {
            return 0;
        }
        if matches!(k, Kind::Cube(Tier::Creative)) {
            return amount.max(0);
        }
        let m = self.mek(p);
        let n = amount.min(m.energy).max(0);
        if exec {
            m.energy -= n;
        }
        n
    }

    /// 往这一面的邻居送电（CableUtils.emit 的一个目标）：通用机械的按焦耳，别的按 FE。返回送出去多少 J。
    pub fn mek_push_energy(&mut self, p: IVec3, d: usize, amount: i64, exec: bool) -> i64 {
        let q = p + crate::place::vec(d);
        let back = world::blocks::opposite(d);
        if kind(self.get(q)).is_some() {
            return amount - self.mek_insert_energy(q, back, amount, exec);
        }
        if self.fe_cap(q, back).is_some_and(|c| c.receive) {
            let fe = j_to_fe(amount).min(i32::MAX as i64) as i32;
            let got = self.fe_receive(q, back, fe, !exec);
            return fe_to_j(got as i64);
        }
        0
    }

    /// 邻居这一面能不能收电。
    pub fn mek_energy_acceptor(&self, p: IVec3, d: usize) -> bool {
        let q = p + crate::place::vec(d);
        let back = world::blocks::opposite(d);
        if kind(self.get(q)).is_some() {
            return self.mek_energy_side(q, back).is_some_and(|s| s.0);
        }
        self.fe_cap(q, back).is_some_and(|c| c.receive)
    }

    /// EmitUtils.sendToAcceptors：把 amount 平分给这些面（收不完的再分给还能收的）。返回送出去多少。
    pub fn mek_emit_energy(&mut self, p: IVec3, dirs: &[usize], amount: i64) -> i64 {
        let mut want: Vec<(usize, i64)> = dirs.iter().filter_map(|&d| {
            let n = self.mek_push_energy(p, d, amount, false);
            (n > 0).then_some((d, n))
        }).collect();
        let mut left = amount;
        let mut sent = 0;
        while left > 0 && !want.is_empty() {
            let share = left / want.len() as i64;
            let rem = left % want.len() as i64;
            // 要得比平分少的先给满
            let small: Vec<usize> = (0..want.len()).filter(|&i| want[i].1 <= share).collect();
            if !small.is_empty() {
                for &i in small.iter().rev() {
                    let (d, n) = want.remove(i);
                    let got = self.mek_push_energy(p, d, n, true);
                    left -= got;
                    sent += got;
                }
                continue;
            }
            for (i, &(d, _)) in want.iter().enumerate() {
                let give = share + if (i as i64) < rem { 1 } else { 0 };
                let got = self.mek_push_energy(p, d, give, true);
                sent += got;
            }
            break;
        }
        sent
    }

    /// 自动输出电（TileComponentEjector.eject ENERGY）：OUTPUT 类的面一起分。
    pub(crate) fn mek_eject_energy(&mut self, p: IVec3, id: BlockId, rate: i64) {
        let Some(k) = kind(id) else { return };
        let Some(c) = self.mek_ref(p).and_then(|m| m.cfg(Trans::Energy)).copied() else { return };
        if !c.eject {
            return;
        }
        let f = facing(id);
        let dirs: Vec<usize> = (0..6).filter(|&r| slot_info(k, Trans::Energy, c.sides[r]).is_some_and(|s| s.output) && dt::can_output(c.sides[r])).map(|r| dir_of(f, r)).collect();
        if dirs.is_empty() {
            return;
        }
        let creative = matches!(k, Kind::Cube(Tier::Creative));
        let have = if creative { i64::MAX } else { self.mek_ref(p).map_or(0, |m| m.energy) };
        let amount = have.min(rate);
        if amount <= 0 {
            return;
        }
        let sent = self.mek_emit_energy(p, &dirs, amount);
        if !creative {
            self.mek(p).energy -= sent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_sides_round_trip() {
        for f in 0..6 {
            for r in 0..6 {
                assert_eq!(rel_of(f, dir_of(f, r)), r, "facing {f} rel {r}");
            }
        }
        // 朝北：左 = 东，右 = 西
        assert_eq!(dir_of(N, rel::LEFT), E);
        assert_eq!(dir_of(N, rel::RIGHT), W);
    }
}
