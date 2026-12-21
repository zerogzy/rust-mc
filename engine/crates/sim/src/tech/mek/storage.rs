//! 能量立方（TileEntityEnergyCube）、流体储罐（TileEntityFluidTank），和方块 / 物品之间带着走的数据（ItemData::Mek）。

use glam::IVec3;
use serde::{Deserialize, Serialize};
use world::BlockId;
use world::blocks::reg;

use super::{Kind, Mek, Tier, kind};
use crate::item::{Slot, Stack};
use crate::place::{DOWN, Edits, UP, on, withb};
use crate::tech::fluid::{self, Fs, Tank};
use crate::tech::{ItemData, data_tag, item_data};

/// EnergyCubeTier：(容量, 每刻输出) J。
pub const CUBE: [(i64, i64); 5] = [(4_000_000, 4_000), (16_000_000, 16_000), (64_000_000, 64_000), (256_000_000, 256_000), (i64::MAX, i64::MAX)];
/// FluidTankTier：(容量, 每刻输出) mB。
pub const FLUID_TANK: [(i32, i32); 5] = [(32_000, 1_000), (64_000, 4_000), (128_000, 16_000), (256_000, 64_000), (i32::MAX, i32::MAX / 2)];
/// ContainerEditMode：BOTH、FILL、EMPTY。
pub const EDIT_BOTH: i64 = 0;
pub const EDIT_FILL: i64 = 1;
pub const EDIT_EMPTY: i64 = 2;

/// 方块拆下来带着走的东西（各机器的 sustained data + 组件 + 格子）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub mek: Mek,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tanks: Vec<Tank>,
    /// 格子（Level::pack 的编号，0 = 空）。
    #[serde(default)]
    pub pack: u32,
}

/// 物品里存的电（J）：能量板、能量立方。
pub fn item_joules(s: &Stack) -> i64 {
    match item_data(s.tag) {
        Some(ItemData::Joules(j)) => *j,
        Some(ItemData::Mek(c)) => c.mek.energy,
        _ => 0,
    }
}

/// 换一份电，别的不变。
pub fn with_joules(s: Stack, j: i64) -> Stack {
    let tag = match item_data(s.tag) {
        Some(ItemData::Mek(c)) => {
            let mut c = (**c).clone();
            c.mek.energy = j;
            data_tag(&ItemData::Mek(Box::new(c)))
        }
        _ if j == 0 => 0,
        _ => data_tag(&ItemData::Joules(j)),
    };
    Stack { tag, ..s }
}

impl Edits<'_> {
    fn slot(&self, p: IVec3, i: usize) -> Slot {
        self.lv.entities.get(&p).and_then(|b| b.items.get(i).copied().flatten())
    }

    fn set_slot(&mut self, p: IVec3, i: usize, s: Slot) {
        let be = self.entity(p);
        if be.items.len() <= i {
            be.items.resize(i + 1, None);
        }
        be.items[i] = s;
    }

    // ---------------- 能量立方 ----------------

    pub(crate) fn cube_tick(&mut self, p: IVec3, id: BlockId, t: Tier) {
        let (cap, rate) = CUBE[t.i()];
        let creative = t == Tier::Creative;
        // chargeSlot.drainContainer：往物品里充（INTERNAL 限速 = 输出）
        if let Some(s) = self.slot(p, 1)
            && let Some((icap, irate)) = super::item_energy(s.name())
            && s.count == 1
        {
            let have = item_joules(&s);
            let stored = if creative { i64::MAX } else { self.mek(p).energy };
            let n = (icap - have).min(irate).min(rate).min(stored).max(0);
            if n > 0 {
                self.set_slot(p, 1, Some(with_joules(s, have.saturating_add(n))));
                if !creative {
                    self.mek(p).energy -= n;
                }
            }
        }
        // dischargeSlot.fillContainerOrConvert：从物品里放电，不是带电的就按能量转换配方
        if let Some(s) = self.slot(p, 0) {
            let need = if creative { 0 } else { cap - self.mek(p).energy };
            if need > 0 {
                if let Some((_, irate)) = super::item_energy(s.name()) {
                    let have = item_joules(&s);
                    let n = have.min(irate).min(rate).min(need);
                    if n > 0 && s.count == 1 {
                        self.set_slot(p, 0, Some(with_joules(s, have - n)));
                        self.mek(p).energy += n;
                    }
                } else if let Some(j) = energy_conversion(&s)
                    && j <= need
                {
                    self.set_slot(p, 0, s.with(s.count - 1));
                    self.mek(p).energy += j;
                }
            }
        }
        let m = self.mek(p);
        let target = if cap <= 0 { 0.0 } else { (m.energy as f64 / cap as f64) as f32 };
        m.scale = super::scale_toward(m.scale, if creative { 1.0 } else { target }, m.energy == 0 && !creative, m.energy >= cap || creative);
        // ejector：能干活才往外送，每刻最多 tier 输出
        if self.mek_redstone_ok(p) {
            self.mek_eject_energy(p, id, rate);
        }
    }

    // ---------------- 流体储罐 ----------------

    pub fn fluid_tank_cap(t: Tier) -> i32 {
        FLUID_TANK[t.i()].0
    }

    pub(crate) fn fluid_tank_tick(&mut self, p: IVec3, id: BlockId, t: Tier) {
        let (cap, rate) = FLUID_TANK[t.i()];
        // valve：顶上灌进来的那一秒画个瀑布
        let m = self.mek(p);
        let v = m.n(0);
        if v > 0 {
            m.set_n(0, v - 1);
            if v == 1 {
                m.set_n(1, 0);
            }
        }
        // inputSlot.handleTank(outputSlot, editMode)
        let mode = self.mek(p).n(2);
        self.tank_slot_io(p, cap, mode);
        let tank = self.tech(p).tanks.first().copied().unwrap_or_default();
        let m = self.mek(p);
        let target = if tank.amount <= 0 { 0.0 } else { tank.amount as f32 / cap as f32 };
        m.scale = super::scale_toward(m.scale, target, tank.amount <= 0, tank.amount >= cap);
        // 开着（潜行右键）就往下面倒
        if on(id, "active") && !tank.is_empty() {
            let below = p - glam::IVec3::Y;
            let mut amount = tank.amount.min(rate);
            if let Some(Kind::FluidTank(bt)) = kind(self.get(below)) {
                let bt_amount = self.tech_ref(below).and_then(|t| t.tanks.first()).map_or(0, |t| t.amount);
                amount = amount.min(FLUID_TANK[bt.i()].0 - bt_amount);
            }
            if amount > 0 {
                let n = self.fluid_fill(below, UP, Fs::new(tank.fluid, amount), true);
                if n > 0 && t != Tier::Creative {
                    self.tech(p).tanks[0].drain(n, true);
                }
            }
        }
    }

    /// FluidInventorySlot.handleTank：桶 / 储罐物品进出（BOTH 先倒进来，倒不进就往外装）。
    pub(crate) fn tank_slot_io(&mut self, p: IVec3, cap: i32, mode: i64) {
        let Some(s) = self.slot(p, 0) else { return };
        let t = &mut self.tech(p).tanks;
        if t.is_empty() {
            t.push(Tank::default());
        }
        let mut tank = t[0];
        // 满桶倒进来
        if mode != EDIT_EMPTY
            && let Some(f) = fluid::bucket_fluid(s.id)
            && tank.fill(Fs::new(f, 1000), cap, false) == 1000
            && self.put_out(p, 1, Stack::named("bucket", 1))
        {
            tank.fill(Fs::new(f, 1000), cap, true);
            self.tech(p).tanks[0] = tank;
            self.set_slot(p, 0, s.with(s.count - 1));
            return;
        }
        // 空桶装出去
        if mode != EDIT_FILL
            && s.name() == "bucket"
            && tank.amount >= 1000
            && let Some(full) = fluid::bucket_of(tank.fluid)
            && self.put_out(p, 1, Some(Stack::new(full, 1)))
        {
            tank.drain(1000, true);
            self.tech(p).tanks[0] = tank;
            self.set_slot(p, 0, s.with(s.count - 1));
        }
    }

    /// 往输出格放一件（放得下才放）。
    fn put_out(&mut self, p: IVec3, i: usize, s: Option<Stack>) -> bool {
        let Some(s) = s else { return false };
        match self.slot(p, i) {
            None => {
                self.set_slot(p, i, Some(s));
                true
            }
            Some(o) if o.same(&s) && o.count + s.count <= crate::item::max_stack(o.id) => {
                self.set_slot(p, i, Some(Stack { count: o.count + s.count, ..o }));
                true
            }
            _ => false,
        }
    }

    /// FluidTankFluidTank.insert：装不下的往上面那个储罐灌；顶上灌进来的记 valve。
    pub(crate) fn fluid_tank_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        let Some(Kind::FluidTank(t)) = kind(self.get(p)) else { return 0 };
        let cap = FLUID_TANK[t.i()].0;
        let tanks = &mut self.tech(p).tanks;
        if tanks.is_empty() {
            tanks.push(Tank::default());
        }
        let mut tank = tanks[0];
        let creative = t == Tier::Creative;
        let n = if creative && tank.is_empty() && exec {
            // 创造储罐：空的时候灌进去就满了
            if tank.fill(f, cap, false) == f.amount {
                tank = Tank { fluid: f.fluid, amount: cap };
            }
            f.amount
        } else {
            tank.fill(f, cap, exec && !creative)
        };
        if exec {
            self.tech(p).tanks[0] = tank;
        }
        let mut total = n;
        if n < f.amount && (tank.fluid == f.fluid || tank.is_empty()) {
            let above = p + glam::IVec3::Y;
            if matches!(kind(self.get(above)), Some(Kind::FluidTank(_))) {
                total += self.fluid_tank_fill(above, DOWN, f.with(f.amount - n), exec);
            }
        }
        if side == UP && exec && total > 0 {
            let m = self.mek(p);
            m.set_n(0, 20);
            m.set_n(1, f.fluid as i64);
        }
        total
    }

    pub(crate) fn fluid_tank_drain(&mut self, p: IVec3, max: i32, exec: bool) -> Fs {
        let Some(Kind::FluidTank(t)) = kind(self.get(p)) else { return Fs::default() };
        let tanks = &mut self.tech(p).tanks;
        let Some(tank) = tanks.first_mut() else { return Fs::default() };
        tank.drain(max, exec && t != Tier::Creative)
    }

    /// 潜行右键：开关往下倒（onSneakRightClick）。
    pub(crate) fn fluid_tank_toggle(&mut self, p: IVec3, id: BlockId) {
        self.set(p, withb(id, "active", !on(id, "active")));
        self.lv.sound(p, "minecraft:ui.button.click", 0.3, 1.0);
    }

    // ---------------- 拆下 / 放下 ----------------

    /// 通用机械的方块拆下来：物品带着电、罐子、面配置、升级、格子（sustained data）。
    pub(crate) fn mek_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let k = kind(id)?;
        let s = Stack::named(reg().block(id).name, 1)?;
        if super::logistic::is_transporter(k) {
            // 走着的东西跟着方块实体撒出来；预测里拿掉
            let list = self.mek_ref(p).map(|m| m.transit.clone()).unwrap_or_default();
            self.tp_removed(&list);
            return Some(vec![s]);
        }
        if matches!(k, Kind::Cable(_) | Kind::Pipe(_)) {
            return Some(vec![s]);
        }
        self.mek_net_flush_at(p);
        let mut mek = self.mek_ref(p).cloned().unwrap_or_default();
        mek.delay = 0;
        mek.active = false;
        mek.powered = false;
        mek.powered_last = false;
        let tanks = self.tech_ref(p).map(|t| t.tanks.clone()).unwrap_or_default();
        let items = self.lv.entities.get_mut(&p).map(|b| std::mem::take(&mut b.items)).unwrap_or_default();
        let pack = self.lv.pack(items);
        let c = Carried { mek, tanks, pack };
        let blank = Carried { mek: Mek::default(), tanks: Vec::new(), pack: 0 };
        let fresh = c.mek.energy == 0 && c.tanks.iter().all(|t| t.is_empty()) && c.pack == 0 && c.mek.n.iter().all(|&v| v == 0) && c.mek.rs == 0 && c.mek.cfg.iter().zip(super::TRANS).all(|(cf, t)| cf.is_none_or(|cf| cf == super::default_cfg(k, t)));
        if fresh || c == blank {
            return Some(vec![s]);
        }
        Some(vec![Stack { tag: data_tag(&ItemData::Mek(Box::new(c))), ..s }])
    }

    /// 放下：把物品带着的装回去。
    pub(crate) fn mek_placed(&mut self, p: IVec3, item: Stack) {
        let Some(k) = kind(self.get(p)) else { return };
        if matches!(k, Kind::Cable(_) | Kind::Pipe(_) | Kind::Transporter(_)) {
            self.mek_net_touch(p);
            return;
        }
        let _ = self.mek(p);
        match item_data(item.tag) {
            Some(ItemData::Mek(c)) => {
                let c = (**c).clone();
                let items = (c.pack as usize).checked_sub(1).and_then(|i| self.lv.packs.get(i)).cloned();
                let t = self.tech(p);
                t.mek = Some(Box::new(c.mek));
                t.tanks = c.tanks;
                if let Some(items) = items {
                    let n = super::slots(k);
                    let mut items = items;
                    items.resize(n.max(items.len()), None);
                    self.entity(p).items = items;
                }
            }
            Some(ItemData::Joules(j)) => self.mek(p).energy = *j,
            _ => {}
        }
        // 创造能量立方：一直是满的
        if k == Kind::Cube(Tier::Creative) {
            self.mek(p).energy = i64::MAX;
        }
        self.mek_neighbor(p, self.get(p));
    }
}

/// ItemStackToEnergyRecipe（energy_conversion）：这件东西能换多少焦。
pub fn energy_conversion(s: &Stack) -> Option<i64> {
    crate::tech::recipe::raw("mekanism:energy_conversion").iter().find_map(|r| {
        let ing = crate::tech::recipe::ing(&r["input"])?;
        ing.test(s).then(|| r["output"].as_i64()).flatten()
    })
}
