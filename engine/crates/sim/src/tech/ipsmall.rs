//! 沉浸原油的小方块：便携式发电机（GasGeneratorTileEntity）、焚油烟囱（FlarestackTileEntity）、
//! 自动润滑器（AutoLubricatorTileEntity），和润滑（LubricatedHandler：自动润滑器、润滑剂罐）。
//!
//! 数据：
//! - 发电机：tanks[0] 燃料，energy 存的电，v0 = fluidTick，v1 = currentFlux，v2 = 在发电。
//! - 焚油烟囱（下面那格）：tanks[0]（250），v0 = 红石反过来，v1 = 在烧，v2 = 这一刻烧了多少。
//! - 自动润滑器（下面那格）：tanks[0]（8000），v0 = count。
//! - 被润滑的机器主方块：lube = 润滑剂罐还剩几刻，lubed = 这一刻有几处在给它上油（客户端加快动画）。

use super::fluid::{self, Fs, Tank};
use super::machine::Mb;
use super::{ItemData, Tk, tk};
use crate::item::Stack;
use crate::place::{Edits, Use, ccw, cw, facing_of, on, vec, withb};
use crate::uses::Hand;
use glam::IVec3;
use world::BlockId;
use world::blocks::{opposite, reg};

/// GasGeneratorTileEntity.FUEL_CAPACITY。
pub const GEN_FUEL: i32 = 8000;
/// IEServerConfig.MACHINES.lvCapConfig：storage / output。
pub const GEN_STORAGE: i64 = 100_000;
pub const GEN_OUTPUT: i32 = 256;
/// FlarestackTileEntity：new FluidTank(250)。
pub const FLARE_CAP: i32 = 250;
/// AutoLubricatorTileEntity：new FluidTank(8000)；润滑剂罐 IPItemStackFluidHandler(8000)。
pub const LUBE_CAP: i32 = 8000;
pub const CAN_CAP: i32 = 8000;
/// OilCanItem.tryLubricateMachine：30 秒。
pub const CAN_TICKS: i32 = 600;

/// IPServerConfig.GENERATION.fuels："流体, 每 20 刻用多少 mB, 每刻发多少 FE"。
pub fn gen_fuel(f: u16) -> Option<(i32, i32)> {
    match fluid::fluid_name(f) {
        "immersivepetroleum:naphtha" => Some((9, 256)),
        "immersivepetroleum:gasoline" => Some((6, 256)),
        "immersivepetroleum:benzol" => Some((6, 256)),
        _ => None,
    }
}

/// FlarestackHandler.isBurnable：immersivepetroleum:burnable_in_flarestack。
pub fn burnable(f: u16) -> bool {
    ["lubricant", "diesel", "diesel_sulfur", "gasoline", "naphtha", "benzol", "petroleum_gas", "kerosene", "plantoil", "creosote", "ethanol"].iter().any(|t| fluid::in_tag(&format!("c:{t}"), f))
}

/// LubricantHandler.getLubeAmount：每 4 刻用多少（c:lubricant 3，c:plantoil 12；0 = 不是润滑剂）。
pub fn lube_amount(f: u16) -> i32 {
    if fluid::in_tag("c:lubricant", f) {
        3
    } else if fluid::in_tag("c:plantoil", f) {
        12
    } else {
        0
    }
}

/// 有 LubricatedHandler 的机器（抽油机、粉碎机、挖掘机）的润滑器位置（RELATIVE_GHOST_POS）。
fn ghost_rel(k: Mb) -> Option<IVec3> {
    match k {
        Mb::Pumpjack => Some(IVec3::new(3, 0, 4)),
        Mb::Crusher => Some(IVec3::new(2, 0, -1)),
        Mb::Excavator => Some(IVec3::new(3, 0, 1)),
        _ => None,
    }
}

/// getGhostBlockPosition：这台机器（主方块 m）的自动润滑器该放哪、朝哪（只看方块状态，客户端也用）。
pub fn lube_ghost(m: IVec3, id: BlockId, k: Mb) -> Option<(IVec3, usize)> {
    let pos = super::multiblock::mb_point(m, id, ghost_rel(k)?.as_dvec3() + 0.5)?.floor().as_ivec3();
    let front = facing_of(id);
    let mirrored = reg().is(id, "mirrored", "true");
    let f = match k {
        Mb::Pumpjack => ccw(if mirrored { opposite(front) } else { front }),
        Mb::Crusher => opposite(front),
        _ => {
            if mirrored {
                cw(front)
            } else {
                ccw(front)
            }
        }
    };
    Some((pos, f))
}

impl Edits<'_> {
    // ---------------- 便携式发电机 ----------------

    /// GasGeneratorTileEntity.tickServer。
    pub(crate) fn gasgen_tick(&mut self, p: IVec3) {
        let powered = self.powered(p);
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        let last = t.v[2] != 0;
        let mut active = false;
        if !powered {
            if t.v[0] == 0
                && let Some((used, flux)) = gen_fuel(t.tanks[0].fluid)
                && t.tanks[0].amount >= used
            {
                t.tanks[0].drain(used, true);
                t.v[1] = flux;
                t.v[0] = 20;
            }
            if t.v[0] > 0 && GEN_STORAGE - t.energy >= t.v[1] as i64 {
                t.energy += t.v[1] as i64;
                active = true;
                t.v[0] -= 1;
            }
        }
        t.v[2] = active as i32;
        if last != active || active {
            self.lv.mark(p);
        }
    }

    /// interact：桶加燃料 / 舀出来；潜行空手（或手里有东西就放进背包）把整台连燃料带电收走。
    pub(crate) fn gasgen_use(&mut self, p: IVec3, h: &mut Hand) -> bool {
        let fuel = h.held.and_then(|s| fluid::bucket_fluid(s.id)).is_none_or(|f| gen_fuel(f).is_some());
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        if fluid::bucket_use(&mut t.tanks[0], GEN_FUEL, h, fuel, true) {
            self.lv.mark(p);
            return true;
        }
        if h.shift {
            let Some(s) = self.gasgen_drop(p).and_then(|v| v.into_iter().next()) else { return false };
            if h.held.is_none() {
                *h.held = Some(s);
            } else {
                h.give.push(s);
            }
            self.set(p, world::AIR);
            return true;
        }
        false
    }

    /// getBlockEntityDrop：带着燃料和电。
    pub(crate) fn gasgen_drop(&self, p: IVec3) -> Option<Vec<Stack>> {
        let s = Stack::named("gas_generator", 1)?;
        let (tank, energy) = self.tech_ref(p).map_or((Tank::default(), 0), |t| (t.tanks.first().copied().unwrap_or_default(), t.energy));
        if tank.is_empty() && energy <= 0 {
            return Some(vec![s]);
        }
        Some(vec![Stack { tag: super::data_tag(&ItemData::Gen { tank, energy }), ..s }])
    }

    /// readOnPlacement。
    pub(crate) fn gasgen_placed(&mut self, p: IVec3, item: Stack) {
        if let Some(ItemData::Gen { tank, energy }) = super::item_data(item.tag) {
            let t = self.tech(p);
            t.tanks = vec![*tank];
            t.energy = (*energy).min(GEN_STORAGE);
        }
    }

    /// 接线的电源：getAvailableEnergy = min(输出上限, 存的)。
    pub(crate) fn gasgen_available(&self, p: IVec3) -> i32 {
        self.tech_ref(p).map_or(0, |t| t.energy.min(GEN_OUTPUT as i64) as i32)
    }

    pub(crate) fn gasgen_extract(&mut self, p: IVec3, amount: i32) -> i32 {
        let t = self.tech(p);
        let got = t.energy.min(amount.max(0) as i64);
        t.energy -= got;
        got as i32
    }

    /// 朝向那面的 MutableEnergyStorage(storage, MAX, output)。
    pub(crate) fn gasgen_receive(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let t = self.tech(p);
        let got = (GEN_STORAGE - t.energy).min(amount.max(0) as i64).max(0);
        if !simulate {
            t.energy += got;
        }
        got as i32
    }

    pub(crate) fn gasgen_take(&mut self, p: IVec3, amount: i32, simulate: bool) -> i32 {
        let t = self.tech(p);
        let got = t.energy.min(amount.clamp(0, GEN_OUTPUT) as i64).max(0);
        if !simulate {
            t.energy -= got;
        }
        got as i32
    }

    /// 顶面的燃料罐：只进能烧的（FuelHandler.isValidFuel）。
    pub(crate) fn gasgen_fill(&mut self, p: IVec3, f: Fs, exec: bool) -> i32 {
        if f.is_empty() || gen_fuel(f.fluid).is_none() {
            return 0;
        }
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        let got = t.tanks[0].fill(f, GEN_FUEL, exec);
        if exec && got > 0 {
            self.lv.mark(p);
        }
        got
    }

    /// 发电机、焚油烟囱的罐往外抽（FluidTank.drain）。
    pub(crate) fn ip_tank_drain(&mut self, p: IVec3, max: i32, exec: bool) -> Fs {
        let Some(tank) = self.lv.entities.get_mut(&p).and_then(|b| b.tech.as_mut()).and_then(|t| t.tanks.first_mut()) else { return Fs::default() };
        let got = tank.drain(max, exec);
        if exec && got.amount > 0 {
            self.lv.mark(p);
        }
        got
    }

    // ---------------- 焚油烟囱 ----------------

    /// FlarestackTileEntity.tickServer：有红石就按信号强度烧罐里的；烧着的时候每 10 刻点着周围一格内的东西。
    pub(crate) fn flare_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        if on(id, "slave") {
            return false;
        }
        let mut rs = self.signal(p) as i32;
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        if t.v[0] != 0 {
            rs = 15 - rs;
        }
        let last = t.v[1] != 0;
        let mut active = false;
        if rs > 0 && t.tanks[0].amount > 0 {
            let want = (FLARE_CAP as f32 * (rs as f32 / 15.0)) as i32;
            let got = t.tanks[0].drain(want, true).amount;
            if got > 0 {
                t.v[2] = got;
                active = true;
            }
        }
        t.v[1] = active as i32;
        let drained = t.v[2];
        if active && self.lv.time % 10 == 0 {
            let bb = crate::collide::Aabb::new(p.as_dvec3() - 1.0, p.as_dvec3() + 2.0);
            let damage = 6.0 * (drained as f32 / FLARE_CAP as f32);
            for i in 0..self.lv.bodies.len() {
                if self.lv.bodies[i].living && self.lv.bodies[i].bbox.intersects(&bb) {
                    self.lv.events.push(crate::level::Event::Flare { body: i, damage });
                }
            }
        }
        if last != active || active {
            self.lv.mark(p);
        }
        true
    }

    /// FlarestackBlock.use：螺丝刀把红石反过来。
    pub(crate) fn flare_screwdriver(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> bool {
        let m = if on(id, "slave") { p - IVec3::Y } else { p };
        if tk(self.get(m)) != Tk::Flare {
            return false;
        }
        let t = self.tech(m);
        t.v[0] ^= 1;
        let inv = t.v[0] != 0;
        h.say = Some((if inv { "chat.immersiveengineering.info.rsControl.invertedOn" } else { "chat.immersiveengineering.info.rsControl.invertedOff" }, Vec::new()));
        self.lv.mark(m);
        true
    }

    /// 液体口：下面那格的底面（getCapability(null / DOWN)）。
    pub(crate) fn flare_fill(&mut self, p: IVec3, f: Fs, exec: bool) -> i32 {
        if f.is_empty() || !burnable(f.fluid) {
            return 0;
        }
        let t = self.tech(p);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        t.tanks[0].fill(f, FLARE_CAP, exec)
    }

    // ---------------- 两格高的（焚油烟囱、自动润滑器） ----------------

    /// setPlacedBy：上面放 slave。
    pub(crate) fn ip_tall_placed(&mut self, p: IVec3, state: BlockId) {
        self.set(p + IVec3::Y, withb(state, "slave", true));
    }

    /// playerWillDestroy：拆上面那格，下面那格照常掉；拆下面那格，上面那格不掉。
    pub(crate) fn ip_tall_broken(&mut self, p: IVec3, was: BlockId) {
        let other = if on(was, "slave") { p - IVec3::Y } else { p + IVec3::Y };
        let o = self.get(other);
        if !reg().same_block(o, was) || on(o, "slave") == on(was, "slave") {
            return;
        }
        if on(was, "slave") {
            for s in self.ie_drop(other, o).unwrap_or_else(|| Stack::named(reg().block(o).name, 1).into_iter().collect()) {
                self.lv.events.push(crate::level::Event::Pop { pos: other, stack: s });
            }
        }
        let left = self.leftover(o);
        self.set(other, left);
    }

    // ---------------- 自动润滑器 ----------------

    /// 上面那格（slave）的液体口（getCapability(null / UP)）通到下面那格的罐。
    pub(crate) fn lube_fill(&mut self, p: IVec3, f: Fs, exec: bool) -> i32 {
        if f.is_empty() || lube_amount(f.fluid) == 0 {
            return 0;
        }
        let m = p - IVec3::Y;
        let t = self.tech(m);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        let got = t.tanks[0].fill(f, LUBE_CAP, exec);
        if exec && got > 0 {
            self.lv.mark(m);
        }
        got
    }

    pub(crate) fn lube_drain(&mut self, p: IVec3, max: i32, exec: bool) -> Fs {
        let m = p - IVec3::Y;
        let t = self.tech(m);
        let Some(tank) = t.tanks.first_mut() else { return Fs::default() };
        let got = tank.drain(max, exec);
        if exec && got.amount > 0 {
            self.lv.mark(m);
        }
        got
    }

    /// interact：哪一格都通到下面那格的罐（桶）。
    pub(crate) fn lube_use(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> bool {
        let m = if on(id, "slave") { p - IVec3::Y } else { p };
        if tk(self.get(m)) != Tk::AutoLube {
            return false;
        }
        let ok = h.held.and_then(|s| fluid::bucket_fluid(s.id)).is_none_or(|f| lube_amount(f) > 0);
        let t = self.tech(m);
        if t.tanks.is_empty() {
            t.tanks.push(Tank::default());
        }
        if fluid::bucket_use(&mut t.tanks[0], LUBE_CAP, h, ok, true) {
            self.lv.mark(m);
        }
        true
    }

    pub(crate) fn lube_drop(&self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        if on(id, "slave") {
            return Some(Vec::new());
        }
        let s = Stack::named("auto_lubricator", 1)?;
        let tank = self.tech_ref(p).and_then(|t| t.tanks.first().copied()).unwrap_or_default();
        Some(vec![if tank.is_empty() { s } else { Stack { tag: super::data_tag(&ItemData::Fluid(tank)), ..s } }])
    }

    pub(crate) fn lube_placed(&mut self, p: IVec3, item: Stack) {
        if let Some(ItemData::Fluid(t)) = super::item_data(item.tag) {
            self.tech(p).tanks = vec![*t];
        }
    }

    // ---------------- 润滑 ----------------

    /// getGhostBlockPosition。
    pub fn lube_ghost(&self, m: IVec3, id: BlockId, k: Mb) -> Option<(IVec3, usize)> {
        lube_ghost(m, id, k)
    }

    /// isMachineEnabled。
    fn lube_enabled(&mut self, m: IVec3, id: BlockId, k: Mb) -> bool {
        match k {
            Mb::Excavator => self.wheel_of(m, id).is_some_and(|w| self.tech_ref(w).is_some_and(|t| t.v[0] != 0)),
            _ => self.tech_ref(m).is_some_and(|t| t.v[0] != 0),
        }
    }

    /// lubricateServer：每 4 下多走一刻。
    fn lubricate(&mut self, m: IVec3, id: BlockId, k: Mb, ticks: i32) {
        if ticks % 4 != 0 {
            return;
        }
        match k {
            Mb::Pumpjack => self.pumpjack_tick(m, id),
            Mb::Crusher => self.press_tick(m, id, k),
            _ => {
                if let Some(w) = self.wheel_of(m, id) {
                    self.wheel_tick(w);
                }
            }
        }
    }

    /// 机器主方块每刻走完以后：旁边摆对了的自动润滑器（AutoLubricatorTileEntity.tickServer）和润滑剂罐抹的油
    /// （CommonEventHandler.handleLubricatingMachines）各给它多走一点。
    pub(crate) fn lube_tick(&mut self, m: IVec3, id: BlockId, k: Mb) {
        if ghost_rel(k).is_none() {
            return;
        }
        let mut n = 0;
        if let Some((pos, f)) = self.lube_ghost(m, id, k) {
            let lid = self.get(pos);
            let target = pos + vec(f);
            if tk(lid) == Tk::AutoLube
                && !on(lid, "slave")
                && facing_of(lid) == f
                && self.mb_master(target, self.get(target)).is_some_and(|x| x.0 == m)
                && let Some(tank) = self.tech_ref(pos).and_then(|t| t.tanks.first().copied())
                && lube_amount(tank.fluid) > 0
                && tank.amount >= lube_amount(tank.fluid)
                && self.lube_enabled(m, id, k)
            {
                let count = self.tech_ref(pos).map_or(0, |t| t.v[0]);
                self.lubricate(m, id, k, count);
                let t = self.tech(pos);
                if count % 4 == 0 {
                    t.tanks[0].drain(lube_amount(tank.fluid), true);
                }
                t.v[0] = count.wrapping_add(1);
                self.lv.mark(pos);
                n += 1;
            }
        }
        let ticks = self.tech_ref(m).map_or(0, |t| t.lube);
        if ticks > 0 {
            if self.lube_enabled(m, id, k) {
                self.lubricate(m, id, k, ticks);
                n += 1;
            }
            let t = self.tech(m);
            t.lube -= 1;
            if t.lube == 0 {
                self.lv.mark(m);
            }
        }
        let w = if k == Mb::Excavator { self.wheel_of(m, id) } else { None };
        for q in std::iter::once(m).chain(w) {
            let t = self.tech(q);
            if t.lubed != n {
                t.lubed = n;
                self.lv.mark(q);
            }
        }
    }

    /// LubricatedHandler.lubricateTile（不累加）：已经抹得更久就不抹。
    fn lubricate_tile(&mut self, p: IVec3, ticks: i32) -> bool {
        let id = self.get(p);
        let Some((m, _)) = self.mb_master(p, id) else { return false };
        let Some(k) = super::machine::mb_of(id) else { return false };
        if ghost_rel(k).is_none() {
            return false;
        }
        let t = self.tech(m);
        if t.lube >= ticks {
            return false;
        }
        t.lube = ticks;
        true
    }

    /// OilCanItem.useOn：点有液体口的方块就和它倒来倒去（FluidUtil.interactWithFluidHandler），不然给机器抹油。
    pub(crate) fn oil_can_use(&mut self, u: &Use, h: &mut Hand) -> bool {
        let Some(s) = *h.held else { return false };
        let p = u.pos;
        let mut can = match super::item_data(s.tag) {
            Some(ItemData::Fluid(t)) => *t,
            _ => Tank::default(),
        };
        let store = |h: &mut Hand, can: Tank| {
            *h.held = Some(if can.is_empty() { Stack { tag: 0, ..s } } else { Stack { tag: super::data_tag(&ItemData::Fluid(can)), ..s } });
        };
        if self.fluid_cap(p, u.face) {
            // tryFillContainer：从方块里舀
            let room = CAN_CAP - can.amount.max(0);
            if room > 0 {
                let sim = self.fluid_drain(p, u.face, room, false);
                if !sim.is_empty() && lube_amount(sim.fluid) > 0 && (can.is_empty() || can.fluid == sim.fluid) {
                    let got = self.fluid_drain(p, u.face, sim.amount, true);
                    can.fill(got, CAN_CAP, true);
                    store(h, can);
                    self.lv.sound(p, "item.bucket.fill", 1.0, 1.0);
                    return true;
                }
            }
            // tryEmptyContainer：倒进方块
            if !can.is_empty() {
                let put = self.fluid_fill(p, u.face, can.stack(), true);
                if put > 0 {
                    can.drain(put, true);
                    store(h, can);
                    self.lv.sound(p, "item.bucket.empty", 1.0, 1.0);
                    return true;
                }
            }
        }
        // tryLubricateMachine
        let need = lube_amount(can.fluid) * 5 * 20;
        if need > 0 && can.amount >= need && self.lubricate_tile(p, CAN_TICKS) {
            self.lv.sound(p, "item.bucket.empty", 1.0, 1.0);
            if !h.creative {
                can.drain(need, true);
                store(h, can);
            }
            return true;
        }
        false
    }
}
