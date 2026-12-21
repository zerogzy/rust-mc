//! 通用机械方块对外的口：右键（BlockMekanism.useItemOn / useWithoutItem）、比较器、流体口、物品口
//! （面配置决定哪一面能进哪几格、能出哪几格）。

use glam::IVec3;

use super::storage::{CUBE, FLUID_TANK};
use super::{Kind, Trans, kind, slot_info};
use crate::item::{Slot, Stack};
use crate::place::Edits;
use crate::tech::fluid::{self, Fs};
use crate::place::Use;
use crate::uses::{Did, Hand, Menu};

impl Edits<'_> {
    /// 右键。
    pub(crate) fn mek_use(&mut self, u: &Use, h: &mut Hand) -> Did {
        let p = u.pos;
        let id = self.get(p);
        let Some(k) = kind(id) else { return Did::Pass };
        match k {
            Kind::Cable(_) | Kind::Pipe(_) | Kind::Transporter(_) => Did::Pass,
            Kind::FluidTank(t) => {
                // BlockFluidTank.useItemOn：拿着东西不潜行 = 桶进出
                if h.held.is_some() && !h.shift {
                    let cap = FLUID_TANK[t.i()].0;
                    let mut tank = self.tech(p).tanks.first().copied().unwrap_or_default();
                    if fluid::bucket_use(&mut tank, cap, h, true, true) {
                        let t = &mut self.tech(p).tanks;
                        if t.is_empty() {
                            t.push(tank);
                        } else {
                            t[0] = tank;
                        }
                        return Did::Done;
                    }
                }
                // IConfigurable.onSneakRightClick（空手潜行）：开关往下倒
                if h.shift && h.held.is_none() {
                    self.fluid_tank_toggle(p, id);
                    return Did::Done;
                }
                if h.shift { Did::Pass } else { Did::Open(Menu::Device(p)) }
            }
            _ => {
                if h.shift {
                    Did::Pass
                } else {
                    Did::Open(Menu::Device(p))
                }
            }
        }
    }

    /// 比较器（getRedstoneLevel）。
    pub(crate) fn mek_analog(&self, p: IVec3, k: Kind) -> u8 {
        let m = self.mek_ref(p);
        match k {
            Kind::Cube(t) => super::redstone_level(m.map_or(0, |m| m.energy) as f64, CUBE[t.i()].0 as f64),
            Kind::FluidTank(t) => super::redstone_level(self.tech_ref(p).and_then(|x| x.tanks.first()).map_or(0, |x| x.amount) as f64, FLUID_TANK[t.i()].0 as f64),
            Kind::Solar => super::redstone_level(m.map_or(0, |m| m.energy) as f64, super::generator::SOLAR_CAP as f64),
            _ => 0,
        }
    }

    // ---------------- 流体口 ----------------

    /// 这一面能不能收 / 出流体。
    pub fn mek_fluid_side(&self, p: IVec3, side: usize) -> Option<(bool, bool)> {
        match kind(self.get(p))? {
            // FluidTankHelper.forSide：哪面都行
            Kind::FluidTank(_) => Some((true, true)),
            Kind::Pipe(_) => self.pipe_fluid_side(p, side),
            _ => None,
        }
    }

    pub fn mek_fluid_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        match kind(self.get(p)) {
            Some(Kind::FluidTank(_)) => self.fluid_tank_fill(p, side, f, exec),
            Some(Kind::Pipe(_)) => self.mek_pipe_fill(p, side, f, exec),
            _ => 0,
        }
    }

    pub fn mek_fluid_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        let _ = side;
        match kind(self.get(p)) {
            Some(Kind::FluidTank(_)) => self.fluid_tank_drain(p, max, exec),
            _ => Fs::default(),
        }
    }

    // ---------------- 物品口 ----------------

    /// 这一面能碰的格子（input = 往里放 / 否则往外拿）。
    pub(crate) fn mek_item_slots(&self, p: IVec3, side: usize, input: bool) -> Vec<usize> {
        let Some(k) = kind(self.get(p)) else { return Vec::new() };
        match k {
            // InventorySlotHelper.forSide：进格、出格
            Kind::FluidTank(_) => vec![if input { 0 } else { 1 }],
            _ => {
                let Some(info) = self.mek_slot_info(p, Trans::Item, side) else { return Vec::new() };
                if (input && !info.input) || (!input && !info.output) {
                    return Vec::new();
                }
                info.slots
            }
        }
    }

    /// 兼容 ports()：这一面能拿的格子。
    pub(crate) fn mek_ports(&self, p: IVec3, side: usize, input: bool) -> Vec<(IVec3, usize)> {
        self.mek_item_slots(p, side, input).into_iter().map(|i| (p, i)).collect()
    }

    /// 这件东西能不能放进这一格（各格的 insertPredicate）。
    pub(crate) fn mek_slot_accepts(&self, k: Kind, i: usize, s: &Stack) -> bool {
        match k {
            Kind::Cube(_) => match i {
                0 => super::item_energy(s.name()).is_some() || super::storage::energy_conversion(s).is_some(),
                _ => super::item_energy(s.name()).is_some(),
            },
            Kind::FluidTank(_) => i == 0 && (s.name() == "bucket" || fluid::bucket_fluid(s.id).is_some()),
            Kind::Solar => i == 0 && super::generator::charge_accepts(s),
            _ => false,
        }
    }

    /// 这一格的东西现在能不能拿走（各格的 extractPredicate：充满了 / 放空了才放行）。
    pub(crate) fn mek_slot_releases(&self, k: Kind, i: usize, s: &Stack) -> bool {
        match k {
            Kind::Solar => super::generator::charge_releases(s),
            Kind::Cube(_) => match i {
                0 => super::item_energy(s.name()).is_none_or(|_| super::storage::item_joules(s) == 0) && super::storage::energy_conversion(s).is_none(),
                _ => super::item_energy(s.name()).is_some_and(|(cap, _)| super::storage::item_joules(s) >= cap),
            },
            _ => true,
        }
    }

    /// 物品放进来（IItemHandler.insertItem）。不是通用机械返回 None。
    pub(crate) fn mek_put(&mut self, p: IVec3, side: usize, mut s: Stack) -> Option<Slot> {
        let k = kind(self.get(p))?;
        if super::logistic::is_transporter(k) {
            return Some(self.tp_put(p, side, s));
        }
        if matches!(k, Kind::Cable(_) | Kind::Pipe(_)) {
            return Some(Some(s));
        }
        for i in self.mek_item_slots(p, side, true) {
            if !self.mek_slot_accepts(k, i, &s) {
                continue;
            }
            let slot = &mut self.entity(p).items[i];
            let left = crate::item::put(slot, s);
            if left < s.count {
                self.inventory_changed(p);
                match s.with(left) {
                    Some(r) => s = r,
                    None => return Some(None),
                }
            }
        }
        Some(Some(s))
    }

    /// 漏斗从下面拿：第一件能拿的（不是通用机械返回 None）。
    pub(crate) fn mek_pull(&mut self, p: IVec3, side: usize) -> Option<Slot> {
        let k = kind(self.get(p))?;
        for i in self.mek_item_slots(p, side, false) {
            if let Some(s) = self.lv.entities.get(&p).and_then(|b| b.items.get(i).copied().flatten())
                && self.mek_slot_releases(k, i, &s)
            {
                return Some(Some(s));
            }
        }
        Some(None)
    }

    /// 真的拿走 n 个这种东西。
    pub(crate) fn mek_take(&mut self, p: IVec3, side: usize, s: &Stack, n: u8) -> bool {
        if kind(self.get(p)).is_none() {
            return false;
        }
        for i in self.mek_item_slots(p, side, false) {
            let slot = &mut self.entity(p).items[i];
            if let Some(x) = *slot
                && x.same(s)
                && x.count >= n
            {
                *slot = x.with(x.count - n);
                return true;
            }
        }
        false
    }
}

/// 面配置里这种数据管不管这一格（客户端画格子边框颜色用）。
pub fn slot_data_types(k: Kind, slot: usize) -> Vec<u8> {
    (1..10u8).filter(|&d| slot_info(k, Trans::Item, d).is_some_and(|s| s.slots.contains(&slot))).collect()
}

/// 界面上的操作（PacketGuiInteract / PacketSideData / PacketBatchConfiguration / PacketEjectConfiguration）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuiAct {
    /// 红石控制：下一个（左键）/ 上一个（右键）。
    Redstone(bool),
    /// 面配置：传输种类、相对面、点法（0 左键下一个、1 右键上一个、2 Shift = NONE）。
    Side(Trans, usize, u8),
    /// 一次改所有面：传输种类（None = 全部种类）、改成什么。
    Batch(Option<Trans>, u8),
    /// 自动输出开关。
    Eject(Trans),
    /// 流体储罐的容器模式：下一个 / 上一个。
    EditMode(bool),
}

/// ConfigInfo.canEject：有输出组件的那种传输。
pub fn can_eject(k: Kind, t: Trans) -> bool {
    matches!((k, t), (Kind::Cube(_), Trans::Energy))
}

/// DataType.getNext / getPrevious(predicate)：按 DataType 序转一圈找下一个支持的。
pub fn shift_type(k: Kind, t: Trans, d: u8, next: bool) -> u8 {
    let sup = super::supported_types(k, t);
    let mut x = d;
    for _ in 0..10 {
        x = if next { (x + 1) % 10 } else { (x + 9) % 10 };
        if sup.contains(&x) {
            return x;
        }
    }
    d
}

impl Edits<'_> {
    pub fn mek_gui(&mut self, p: IVec3, a: GuiAct) {
        let id = self.get(p);
        let Some(k) = kind(id) else { return };
        match a {
            // TileEntityMekanism.nextRedstoneControl：canPulse 默认 false，只在 DISABLED HIGH LOW 里转
            GuiAct::Redstone(next) => {
                if super::supports_redstone(k) {
                    let m = self.mek(p);
                    m.rs = if next { (m.rs + 1) % 3 } else { (m.rs + 2) % 3 };
                }
            }
            GuiAct::Side(t, r, click) => {
                if !super::transmissions(k).contains(&t) || r >= 6 || k == Kind::Solar {
                    return;
                }
                let m = self.mek(p);
                let Some(c) = m.cfg[t as usize].as_mut() else { return };
                let old = c.sides[r];
                c.sides[r] = match click {
                    0 => shift_type(k, t, old, true),
                    1 => shift_type(k, t, old, false),
                    _ => super::dt::NONE,
                };
                if c.sides[r] != old {
                    self.mek_net_touch(p);
                }
            }
            // PacketBatchConfiguration：支持这个类型的每种传输，开着的面全改
            GuiAct::Batch(t, target) => {
                if k == Kind::Solar {
                    return;
                }
                let mut changed = false;
                for &tr in super::transmissions(k) {
                    if t.is_some_and(|t| t != tr) || !super::supported_types(k, tr).contains(&target) {
                        continue;
                    }
                    let Some(c) = self.mek(p).cfg[tr as usize].as_mut() else { continue };
                    for r in 0..6 {
                        if c.sides[r] != target {
                            c.sides[r] = target;
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.mek_net_touch(p);
                }
            }
            GuiAct::Eject(t) => {
                if can_eject(k, t)
                    && let Some(c) = self.mek(p).cfg[t as usize].as_mut()
                {
                    c.eject = !c.eject;
                }
            }
            GuiAct::EditMode(next) => {
                if matches!(k, Kind::FluidTank(_)) {
                    let m = self.mek(p);
                    let v = m.n(2);
                    m.set_n(2, if next { (v + 1) % 3 } else { (v + 2) % 3 });
                }
            }
        }
        self.lv.tickers.insert(p);
    }
}
