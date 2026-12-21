//! 沉浸工程的单格发电 / 用电设备：动能发电机、风车、水车、温差发电机、外置加热器、充电站。
//!
//! 照原版：DynamoBlockEntity（IRotationAcceptor）、WindmillBlockEntity、WatermillBlockEntity、ThermoelectricGenBlockEntity
//! （ThermoelectricSource 配方）、FurnaceHeaterBlockEntity + VanillaFurnaceHeater、ChargingStationBlockEntity。
//!
//! tech.v：
//! - 风车：0 sails，1 turnSpeed（f32 位），2 rotation（f32 位，原版客户端自己转），3 getActualTurnSpeed（f32 位，画的时候插值用）。
//! - 水车：占位格 0/1 = offset（ww, hh）；主格 2 rotation、3 speed、4 powerOut（f32 位），5 要重算（deferredUpdateTick），
//!   6 发电机在哪边（0 还没找过、1 facing、2 反面）。
//! - 温差发电机：0 energyOutput（0 = 原版的 -1）。
//! - 外置加热器：0..6 各面那台熔炉 blockedUntilGameTime（低 31 位）。
//! - 充电站：0 不在充（原版 charging 取反），1 comparatorOutput；avg[0] averageInsertion，avg[2] 这一刻进了多少。

use super::{Tk, tk};
use crate::item::Stack;
use crate::level::{Kind, kind};
use crate::place::{DOWN, E, Edits, N, S, UP, W, facing_of, horizontal, on, vec, with, withb};
use crate::rules::rules;
use glam::{DVec3, IVec3};
use world::blocks::{DIR_NAMES, opposite, reg};
use world::{AIR, BlockId};

/// IEServerConfig.MACHINES.dynamo_output。
const DYNAMO_OUTPUT: f64 = 3.0;
/// thermoelectric_output。
const THERMO_OUTPUT: f64 = 1.0;
/// FurnaceHeaterBlockEntity：容量、每次最多进多少（max(256, consumption, speedupConsumption)）。
pub const HEATER_CAP: i64 = 32000;
pub const HEATER_IO: i32 = 256;
/// external_heater.consumption / speedupConsumption。
const HEATER_COST: i32 = 8;
const HEATER_SPEEDUP: i32 = 24;
/// ChargingStationBlockEntity：容量、charger_consumption。
pub const CHARGER_CAP: i64 = 32000;
const CHARGER_RATE: i32 = 256;

/// DirectionUtils.VALUES（Direction.values() 的顺序：下上北南西东）。
const VALUES: [usize; 6] = [DOWN, UP, N, S, W, E];

fn fl(v: i32) -> f32 {
    f32::from_bits(v as u32)
}

fn bits(x: f32) -> i32 {
    x.to_bits() as i32
}

/// Direction.getClockWise（水平）。
fn clockwise(d: usize) -> usize {
    match d {
        N => E,
        E => S,
        S => W,
        _ => N,
    }
}

/// 水车的轮子位置（offsetsZ；x 轴朝向时 x、z 对调）。
const WHEEL: [(i32, i32); 16] =
    [(3, 1), (3, 0), (3, -1), (2, -2), (1, -3), (0, -3), (-1, -3), (-2, -2), (-3, -1), (-3, 0), (-3, 1), (-2, 2), (-1, 3), (0, 3), (1, 3), (2, 2)];

fn wheel_pos(i: usize, z_axis: bool) -> DVec3 {
    let (a, y) = WHEEL[i];
    if z_axis { DVec3::new(a as f64, y as f64, 0.0) } else { DVec3::new(0.0, y as f64, a as f64) }
}

/// 物品里的电（EnergyStorage.ITEM）：(存着, 最多)。电容物品（ComponentEnergyStorage）。
pub fn item_energy(s: &Stack) -> Option<(i64, i64)> {
    let cap = match s.name() {
        "capacitor_lv" => super::fe::capacitor(super::Volt::Lv, false).0,
        "capacitor_mv" => super::fe::capacitor(super::Volt::Mv, false).0,
        "capacitor_hv" => super::fe::capacitor(super::Volt::Hv, false).0,
        _ => return None,
    };
    let e = match super::item_data(s.tag) {
        Some(super::ItemData::Stored { energy, .. }) => *energy,
        _ => 0,
    };
    Some((e, cap))
}

/// IEnergyStorage.receiveEnergy（物品）；改了就换 tag。
pub fn item_receive(s: &mut Stack, amount: i32, simulate: bool) -> i32 {
    let Some((e, cap)) = item_energy(s) else { return 0 };
    let got = (cap - e).min(amount.max(0) as i64).max(0);
    if !simulate && got > 0 {
        let sides = match super::item_data(s.tag) {
            Some(super::ItemData::Stored { sides, .. }) => *sides,
            _ => {
                let d = reg().default_of(s.name()).unwrap_or(0);
                std::array::from_fn(|i| super::fe::side_config(d, i))
            }
        };
        s.tag = super::data_tag(&super::ItemData::Stored { energy: e + got, sides });
    }
    got as i32
}

impl Edits<'_> {
    // ---------------- 动能发电机 ----------------

    /// 这一面有 IRotationAcceptor（DynamoBlockEntity：只有朝向那面）。
    pub(crate) fn rotation_acceptor(&self, p: IVec3, side: usize) -> bool {
        let id = self.get(p);
        tk(id) == Tk::Dynamo && facing_of(id) == side
    }

    /// RotationAcceptor.inputRotation：转一下发多少电，挨个推给六面。
    pub(crate) fn dynamo_input(&mut self, p: IVec3, rotation: f64) {
        let mut out = (DYNAMO_OUTPUT / 3.0 * rotation) as i32;
        self.fe_push_out(p, &mut out);
    }

    /// 按 VALUES 顺序往邻居推电，推完为止。
    fn fe_push_out(&mut self, p: IVec3, amount: &mut i32) {
        for d in VALUES {
            let n = p + vec(d);
            if self.fe_cap(n, opposite(d)).is_some() {
                *amount -= self.fe_receive(n, opposite(d), *amount, false);
            }
            if *amount <= 0 {
                break;
            }
        }
    }

    // ---------------- 风车 ----------------

    /// WindmillBlockEntity.tickServer。
    pub(crate) fn windmill_tick(&mut self, p: IVec3, id: BlockId) {
        if self.lv.time as i64 % 128 == ((p.x ^ p.z) & 127) as i64 {
            let old = fl(self.tech(p).v[1]);
            let speed = self.windmill_turn_speed(p, id);
            self.tech(p).v[1] = bits(speed);
            if old != speed {
                self.lv.mark(p);
            }
        }
        let actual = self.windmill_actual(p);
        // tickClient：rotation += getActualTurnSpeed，取小数
        let t = self.tech(p);
        t.v[2] = bits((fl(t.v[2]) + actual as f32) % 1.0);
        t.v[3] = bits(actual as f32);
        if fl(t.v[1]) != 0.0 {
            let f = facing_of(id);
            let out = p + vec(opposite(f));
            if self.rotation_acceptor(out, f) {
                let power = actual * 2400.0;
                self.dynamo_input(out, power.abs());
            }
        }
    }

    /// getActualTurnSpeed。
    fn windmill_actual(&self, p: IVec3) -> f64 {
        let Some(t) = self.tech_ref(p) else { return 0.0 };
        let turn = fl(t.v[1]);
        if turn == 0.0 {
            return 0.0;
        }
        let mut m = 5.0e-5;
        if !self.lv.weather.is_raining() {
            m *= 0.75;
        }
        if !self.lv.weather.is_thundering() {
            m *= 0.66;
        }
        m *= self.windmill_biome(p) as f64;
        m *= (0.5 + t.v[0] as f32 * 0.125) as f64;
        m * turn as f64
    }

    /// WindmillBiome 配方（海洋 1.15）。
    fn windmill_biome(&self, p: IVec3) -> f32 {
        let Some(bits) = self.world.biomes(p.x, p.z) else { return 1.0 };
        for r in super::recipe::raw("immersiveengineering:windmill_biome") {
            let tag = r["biomeTag"].as_str().unwrap_or("");
            let want = super::mineral::tag_bits(tag.strip_prefix("minecraft:").unwrap_or(tag));
            if want == u16::MAX || bits & want != 0 {
                return r["modifier"].as_f64().unwrap_or(1.0) as f32;
            }
        }
        1.0
    }

    /// computeTurnSpeed：叶片扫过的地方要空着，前面 7 格越空转得越快（别的风车挡着扣得多）。
    fn windmill_turn_speed(&self, p: IVec3, id: BlockId) -> f32 {
        let f = facing_of(id);
        if !horizontal(f) {
            return 0.0;
        }
        let cw = vec(clockwise(f));
        let width = |hh: i32| match hh.abs() {
            4 => 1,
            3 => 2,
            2 => 3,
            _ => 4,
        };
        let empty = |q: IVec3| self.get(q) == AIR;
        for hh in -4..=4 {
            let r = width(hh);
            for ww in -r..=r {
                if (hh != 0 || ww != 0) && !empty(p + cw * ww + IVec3::Y * hh) {
                    return 0.0;
                }
            }
        }
        let mut turn = 0.0f32;
        let mut blocked = 0;
        for hh in -4..=4 {
            let r = width(hh);
            for ww in -r..=r {
                for dd in 1..8 {
                    let q = p + IVec3::Y * hh + vec(f) * dd + cw * ww;
                    let s = self.get(q);
                    if s == AIR {
                        turn += 1.0;
                    } else if tk(s) == Tk::Windmill {
                        blocked += 20;
                        turn -= 179.0;
                    } else {
                        blocked += 1;
                    }
                }
            }
            if blocked > 100 {
                return 0.0;
            }
        }
        turn
    }

    /// WindmillBlockEntity.interact：拿着风车帆就装一片（最多 8 片）。
    pub(crate) fn windmill_use(&mut self, p: IVec3, h: &mut crate::uses::Hand) -> bool {
        if h.held.is_some_and(|s| s.name() == "windmill_sail") && self.tech_ref(p).map_or(0, |t| t.v[0]) < 8 {
            self.tech(p).v[0] += 1;
            if !h.creative {
                h.spend();
            }
            self.lv.mark(p);
            return true;
        }
        false
    }

    // ---------------- 水车 ----------------

    /// 水车这一格的主格（占位格按 offset 找回去）。
    pub(crate) fn watermill_master(&self, p: IVec3, id: BlockId) -> IVec3 {
        if !on(id, "multiblockslave") {
            return p;
        }
        let (ww, hh) = self.tech_ref(p).map_or((0, 0), |t| (t.v[0], t.v[1]));
        let z = matches!(facing_of(id), N | S);
        p - IVec3::new(if z { ww } else { 0 }, hh, if z { 0 } else { ww })
    }

    /// 占位格的位置（placeDummies / canIEBlockBePlaced 的那 20 格）。
    pub(crate) fn watermill_cells(p: IVec3, z_axis: bool) -> impl Iterator<Item = (IVec3, i32, i32)> {
        (-2..=2).flat_map(move |hh| {
            (-2..=2).filter_map(move |ww: i32| {
                ((hh > -2 && hh < 2 || ww > -2 && ww < 2) && (hh != 0 || ww != 0))
                    .then(|| (p + IVec3::new(if z_axis { ww } else { 0 }, hh, if z_axis { 0 } else { ww }), ww, hh))
            })
        })
    }

    fn is_watermill(&self, q: IVec3) -> Option<BlockId> {
        let id = self.get(q);
        (tk(id) == Tk::Watermill).then_some(id)
    }

    /// WatermillBlockEntity.tickServer（只有主格动：占位格的 tick 原版也跑，但找不到发电机，什么都不做）。
    pub(crate) fn watermill_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        if on(id, "multiblockslave") {
            return false;
        }
        let f = facing_of(id);
        let t = self.tech(p);
        t.v[2] = bits((fl(t.v[2]) + fl(t.v[3])) % 1.0);
        let (power, which, redo) = (fl(t.v[4]) as f64, t.v[6], t.v[5] != 0);
        let dyn_at = match which {
            1 => Some((p + vec(f), opposite(f))),
            2 => Some((p + vec(opposite(f)), f)),
            _ => None,
        };
        if let Some((q, side)) = dyn_at
            && power > 0.0
            && self.rotation_acceptor(q, side)
        {
            self.dynamo_input(q, power);
            if self.lv.time as i64 % 1024 == ((p.x ^ p.z) & 1023) as i64 {
                self.watermill_update(p, None);
            }
        }
        if which == 0 || redo {
            self.watermill_update(p, None);
        }
        true
    }

    /// onNeighborBlockChange → master.setShouldUpdate。
    pub(crate) fn watermill_changed(&mut self, p: IVec3, id: BlockId) {
        let m = self.watermill_master(p, id);
        if self.is_watermill(m).is_some() {
            self.tech(m).v[5] = 1;
        }
    }

    /// handleUpdate：找发电机；找到了就把同一根轴上最多 3 个水车的力矩加起来，没找到就让轴上的邻居去找。
    fn watermill_update(&mut self, p: IVec3, search: Option<usize>) {
        let Some(id) = self.is_watermill(p) else { return };
        let f = facing_of(id);
        let facing_cap = self.rotation_acceptor(p + vec(f), opposite(f));
        let opp_cap = self.rotation_acceptor(p + vec(opposite(f)), f);
        self.tech(p).v[6] = if facing_cap { 1 } else { 2 };
        if facing_cap || opp_cap {
            let step = vec(if facing_cap { opposite(f) } else { f });
            let (mut power, mut speed) = (0.0f64, 0.0f64);
            if !self.watermill_blocked(p, id) {
                let mut wheels = 1;
                let mut torque = self.watermill_torque(p, id);
                for i in 1..3 {
                    let q = p + step * i;
                    let Some(qid) = self.is_watermill(q) else { break };
                    if self.watermill_blocked(q, qid) {
                        break;
                    }
                    torque += self.watermill_torque(q, qid);
                    wheels += 1;
                }
                power = torque.abs();
                speed = 2.5e-4 * torque / wheels as f64;
            }
            let t = self.tech(p);
            t.v[4] = bits(power as f32);
            t.v[3] = bits(speed as f32);
            let rot = t.v[2];
            self.lv.mark(p);
            let mut blocked = false;
            for i in 1..3 {
                let q = p + step * i;
                if let Some(qid) = self.is_watermill(q) {
                    blocked = blocked || self.watermill_blocked(q, qid);
                    let t = self.tech(q);
                    t.v[3] = if blocked { 0 } else { bits(speed as f32) };
                    t.v[2] = if blocked { 0 } else { rot };
                }
                self.lv.mark(q);
            }
        } else if let Some(s) = search {
            if self.is_watermill(p + vec(s)).is_some() {
                self.watermill_update(p + vec(s), Some(s));
            }
        } else {
            for d in [f, opposite(f)] {
                if self.is_watermill(p + vec(d)).is_some() {
                    self.watermill_update(p + vec(d), Some(d));
                }
            }
        }
        self.tech(p).v[5] = 0;
    }

    fn face_full(&self, q: IVec3, d: usize) -> bool {
        reg().state(self.get(q)).sturdy(d, world::blocks::Support::Full)
    }

    /// isBlocked：轮子扫过的外圈有实心面就转不动。
    fn watermill_blocked(&self, p: IVec3, id: BlockId) -> bool {
        let f = facing_of(id);
        let z = matches!(f, N | S);
        let sides: [usize; 2] = if z { [E, W] } else { [S, N] };
        for y in [UP, DOWN] {
            for w in sides {
                let q = p + vec(w) * 2 + vec(y) * 2;
                if self.face_full(q, opposite(w)) || self.face_full(q, opposite(y)) {
                    return true;
                }
            }
        }
        // side.getClockWise(axis) / getCounterClockWise(axis)：绕轴转 90°
        let around = |d: usize, cw: bool| -> usize {
            let order: [usize; 4] = if z { [UP, E, DOWN, W] } else { [UP, N, DOWN, S] };
            let i = order.iter().position(|&x| x == d).unwrap_or(0);
            let k = if cw { (i + 1) % 4 } else { (i + 3) % 4 };
            order[k]
        };
        let all: [usize; 4] = if z { [E, W, UP, DOWN] } else { [S, N, UP, DOWN] };
        for side in all {
            for q in [p + vec(side) * 3 + vec(around(side, true)), p + vec(side) * 3, p + vec(side) * 3 + vec(around(side, false))] {
                if self.face_full(q, opposite(side)) {
                    return true;
                }
            }
        }
        false
    }

    fn scaled_flow(&self, q: IVec3) -> DVec3 {
        match crate::fluid::fluid_of(self.get(q)) {
            Some(f) => self.flow(q) * (f.amount as f64 / 9.0),
            None => DVec3::ZERO,
        }
    }

    fn liquid_at(&self, q: IVec3) -> Option<crate::fluid::Fluid> {
        crate::fluid::fluid_of(self.get(q))
    }

    /// getIFScaledTorque。
    fn watermill_torque(&self, p: IVec3, id: BlockId) -> f64 {
        let z = matches!(facing_of(id), N | S);
        let overshot = self.watermill_overshot(p, z);
        let mut torque = DVec3::ZERO;
        let n = if overshot { 16 } else { 11 };
        for i in 0..n {
            let pos = wheel_pos(i, z);
            torque += pos.cross(self.scaled_flow(p + pos.as_ivec3()));
        }
        if !overshot && torque.length() >= 3.25 {
            // getBreastshotTorque：水从侧面冲过来，额外推一把
            let k = 2.9116;
            torque = (torque
                + if z { DVec3::new(0.0, 0.0, if torque.z > 0.0 { k } else { -k }) } else { DVec3::new(if torque.x > 0.0 { k } else { -k }, 0.0, 0.0) })
                * 1.35f32 as f64;
        }
        let torque = torque + self.watermill_resistance(p, torque, z);
        (if z { torque.z } else { torque.x }) * 1.25
    }

    /// getOvershot：上面或两边高处有水。
    fn watermill_overshot(&self, p: IVec3, z: bool) -> bool {
        let o = |a: i32, y: i32| p + if z { IVec3::new(a, y, 0) } else { IVec3::new(0, y, a) };
        let wet = |q: IVec3| self.liquid_at(q).is_some();
        let high = |q: IVec3| self.liquid_at(q).is_some_and(|f| f.amount as f32 / 9.0 > 0.8);
        wet(o(-1, 3)) || wet(o(0, 3)) || wet(o(1, 3)) || wet(o(-2, 2)) || wet(o(2, 2)) || high(o(-3, 1)) || high(o(3, 1))
    }

    /// getResistanceTorque：泡在静水（水源）里的格子往回拖。
    fn watermill_resistance(&self, p: IVec3, torque: DVec3, z: bool) -> DVec3 {
        let mut r = DVec3::ZERO;
        if torque.length().abs() < 0.1f32 as f64 {
            return r;
        }
        for i in 0..16 {
            let pos = wheel_pos(i, z);
            let src = self.liquid_at(p + pos.as_ivec3()).is_some_and(|f| f.source);
            let res = if src { 2.0 + 0.1 * torque.length() } else { 0.0 };
            r += if z {
                DVec3::new(0.0, 0.0, if torque.z > 0.0 { -res } else { res })
            } else {
                DVec3::new(if torque.x > 0.0 { -res } else { res }, 0.0, 0.0)
            };
        }
        if r.length() > torque.length() { torque * -0.9 } else { r }
    }

    // ---------------- 温差发电机 ----------------

    /// ThermoelectricGenBlockEntity.tickServer。
    pub(crate) fn thermo_tick(&mut self, p: IVec3) {
        if self.lv.time as i64 % 1024 == ((p.x ^ p.z) & 1023) as i64 {
            self.thermo_recalc(p);
        }
        let mut out = self.tech_ref(p).map_or(0, |t| t.v[0]);
        if out > 0 {
            self.fe_push_out(p, &mut out);
        }
    }

    /// recalculateEnergyOutput：下/上、北/南、西/东三对，两头都有东西且都有温度，按温差开方算。
    pub(crate) fn thermo_recalc(&mut self, p: IVec3) {
        let mut energy = 0;
        for d in [DOWN, N, W] {
            let (a, b) = (p + vec(d), p + vec(opposite(d)));
            if self.get(a) != AIR && self.get(b) != AIR {
                let (t0, t1) = (self.temperature(a), self.temperature(b));
                if t0 > -1 && t1 > -1 {
                    let diff = (t0 - t1).abs();
                    energy += ((diff as f64).sqrt() / 2.0 * THERMO_OUTPUT) as i32;
                }
            }
        }
        self.tech(p).v[0] = energy;
    }

    /// getTemperature：流体按 FluidType 温度（水 300、岩浆 1300），别的看 ThermoelectricSource 配方。
    fn temperature(&self, q: IVec3) -> i32 {
        let id = self.get(q);
        if let Some(f) = crate::fluid::fluid_of(id) {
            return if f.lava { 1300 } else { 300 };
        }
        for r in super::recipe::raw("immersiveengineering:thermoelectric_source") {
            let hit = if let Some(b) = r["singleBlock"].as_str() {
                reg().block(id).name == b.strip_prefix("minecraft:").unwrap_or(b)
            } else if let Some(t) = r["blockTag"].as_str() {
                block_in_tag(id, t)
            } else {
                false
            };
            if hit {
                return r["tempKelvin"].as_i64().unwrap_or(-1) as i32;
            }
        }
        -1
    }

    // ---------------- 外置加热器 ----------------

    /// FurnaceHeaterBlockEntity.tickServer。
    pub(crate) fn heater_tick(&mut self, p: IVec3, id: BlockId) {
        let before = on(id, "active");
        let rs = self.powered(p);
        let mut active = before && rs;
        let energy = self.tech_ref(p).map_or(0, |t| t.energy);
        if energy > 3200 || before {
            for d in VALUES {
                let q = p + vec(d);
                let f = self.get(q);
                if kind(f) != Kind::Furnace || reg().block(f).name != "furnace" {
                    continue;
                }
                let avail = self.tech_ref(p).map_or(0, |t| t.energy) as i32;
                let used = self.heat_furnace(p, d, q, avail, rs);
                if used > 0 {
                    self.tech(p).energy -= used as i64;
                    active = true;
                }
            }
        }
        if active != before {
            self.set(p, withb(id, "active", active));
        }
    }

    /// VanillaFurnaceHeater.doHeatTick。
    fn heat_furnace(&mut self, p: IVec3, d: usize, q: IVec3, avail: i32, rs: bool) -> i32 {
        let now = (self.lv.time & 0x7fff_ffff) as i32;
        let until = self.tech_ref(p).map_or(0, |t| t.v[d]);
        if now.wrapping_sub(until) < 0 {
            return 0;
        }
        let furnace = self.get(q);
        let be = self.entity(q);
        let can_cook = be.items[0].is_some_and(|s| {
            rules().smelt_in("furnace", s.id).is_some_and(|(o, _)| {
                be.items[2].is_none_or(|e| e.id == o && e.count as u32 + 1 <= e.max() as u32)
            })
        });
        let mut used = 0;
        if can_cook || rs {
            let burn = be.data[0] as i32;
            if burn < 200 {
                let ratio = HEATER_COST.max(1);
                if burn == 0 && avail < ratio {
                    self.tech(p).v[d] = now.wrapping_add(20) & 0x7fff_ffff;
                    return 0;
                }
                let attempt = 4.min(200 - burn);
                let heat = avail.min(attempt * ratio) / ratio;
                if heat > 0 {
                    be.data[0] = (burn + heat) as u16;
                    used += heat * ratio;
                    if !on(furnace, "lit") {
                        self.set(q, withb(furnace, "lit", true));
                    }
                }
            }
            let be = self.entity(q);
            if can_cook && be.data[0] >= 200 && (be.data[2] as i32) < be.data[3] as i32 - 1 && avail - used > HEATER_SPEEDUP {
                used += HEATER_SPEEDUP;
                be.data[2] += 1;
            }
        }
        used
    }

    // ---------------- 充电站 ----------------

    /// ChargingStationBlockEntity.tickServer。
    pub(crate) fn charger_tick(&mut self, p: IVec3) {
        let t = self.tech(p);
        // AveragingEnergyStorage.updateAverage
        t.avg[0] = (t.avg[0] as f64 * 0.5 + t.avg[2] as f64 * 0.5).round() as i32;
        t.avg[1] = (t.avg[1] as f64 * 0.5 + t.avg[3] as f64 * 0.5).round() as i32;
        t.avg[2] = 0;
        t.avg[3] = 0;
        let be = self.entity(p);
        if be.items.is_empty() {
            be.items.push(None);
        }
        let mut item = be.items[0];
        let ie = item.as_ref().and_then(item_energy);
        if let (Some((stored, max)), Some(s)) = (ie, item.as_mut()) {
            let t = self.tech(p);
            if t.v[0] == 0 {
                if t.energy == 0 {
                    t.v[0] = 1;
                    self.lv.mark(p);
                    return;
                }
                let space = (max - stored) as i32;
                if space > 0 {
                    let dec = 10 * stored / max;
                    let insert = space.min(t.avg[0].max(CHARGER_RATE));
                    let can = item_receive(&mut s.clone(), insert, true).min(t.energy.min(insert as i64) as i32);
                    let took = t.energy.min(can as i64) as i32;
                    t.energy -= took as i64;
                    t.avg[3] += can;
                    let mut now = stored;
                    if took > 0 {
                        now += item_receive(s, took, false) as i64;
                    }
                    self.entity(p).items[0] = item;
                    if dec != 10 * now / max {
                        self.lv.mark(p);
                    }
                }
            } else if t.energy as f64 >= CHARGER_CAP as f64 * 0.95 {
                t.v[0] = 0;
                self.lv.mark(p);
            }
        }
        if self.lv.time as i64 % 32 == ((p.x ^ p.z) & 31) as i64 {
            let charge = self.lv.entities.get(&p).and_then(|b| b.items.first().copied().flatten()).and_then(|s| item_energy(&s)).map_or(0.0, |(e, m)| if m > 0 { e as f32 / m as f32 } else { 0.0 });
            let i = (15.0 * charge) as i32;
            if i != self.tech(p).v[1] {
                self.tech(p).v[1] = i;
                self.analog_changed(p);
            }
        }
    }

    /// ChargingStationBlockEntity.interact：能充电的东西放进去（手里的换出来），不然把里面的拿出来。
    pub(crate) fn charger_use(&mut self, p: IVec3, h: &mut crate::uses::Hand) -> bool {
        let be = self.entity(p);
        if be.items.is_empty() {
            be.items.push(None);
        }
        if let Some(s) = *h.held
            && item_energy(&s).is_some()
        {
            let old = be.items[0].take();
            be.items[0] = Some(s);
            *h.held = old;
            self.lv.mark(p);
            return true;
        }
        if let Some(s) = be.items[0].take() {
            h.give.push(s);
            self.lv.mark(p);
            return true;
        }
        false
    }
}

/// 方块在不在这个方块标签里（ThermoelectricSource.blockTag）。
fn block_in_tag(id: BlockId, t: &str) -> bool {
    let name = reg().block(id).name;
    let items = rules().tag(t.strip_prefix("minecraft:").unwrap_or(t));
    if !items.is_empty() {
        return items.iter().any(|&i| i < world::blocks::ITEM_BASE && reg().same_block(i, id));
    }
    // 方块标签 minecraft:snow（物品标签里没有）
    t == "minecraft:snow" && matches!(name, "snow" | "snow_block" | "powder_snow")
}

/// 放下时的朝向（PlacementLimitation + mirrorFacingOnPlacement）。
pub(crate) fn placed_facing(t: Tk, u: &crate::place::Use) -> Option<usize> {
    let yaw = crate::place::from_yaw(u.yaw);
    Some(match t {
        // HORIZONTAL，反过来
        Tk::Dynamo | Tk::Charger => opposite(yaw),
        // HORIZONTAL + mirrorFacingOnPlacement（工具箱）
        Tk::Toolbox => opposite(yaw),
        // 便携式发电机：HORIZONTAL；自动润滑器：getHorizontalDirection
        Tk::GasGen | Tk::AutoLube => yaw,
        // HORIZONTAL（溜槽、园艺玻璃罩、刀片刺网）
        Tk::Chute | Tk::Cloche | Tk::RazorWire | Tk::StripCurtain | Tk::CraftTable => yaw,
        // PISTON_INVERTED（电磁铁）
        Tk::Electromagnet => opposite(crate::place::nearest(u.yaw, u.pitch)[0]),
        // PISTON_INVERTED_NO_DOWN，潜行反过来（蓝图架）
        Tk::BpShelf => {
            let f = crate::place::nearest(u.yaw, u.pitch)[0];
            let f = if f == crate::place::DOWN { crate::place::UP } else { opposite(f) };
            if u.shift { opposite(f) } else { f }
        }
        // HORIZONTAL_PREFER_SIDE（机器接口）
        Tk::MachineInterface => {
            if horizontal(u.face) {
                opposite(u.face)
            } else {
                yaw
            }
        }
        // HORIZONTAL，潜行反过来（逻辑单元）
        Tk::LogicUnit => {
            if u.shift { opposite(yaw) } else { yaw }
        }
        // SIDE_CLICKED_INVERTED（阀门）
        Tk::Valve => opposite(u.face),
        // 提灯、笼灯（getStateForPlacement = 点的面）、探照灯（SIDE_CLICKED）
        Tk::Lantern | Tk::Cagelamp | Tk::Floodlight => u.face,
        // FIXED_DOWN（电灯）
        Tk::ELantern => crate::place::DOWN,
        // HORIZONTAL_PREFER_SIDE，反过来
        Tk::Windmill | Tk::Watermill => {
            if horizontal(u.face) {
                u.face
            } else {
                opposite(yaw)
            }
        }
        // PISTON_LIKE，潜行反过来
        Tk::Heater | Tk::Batcher | Tk::Turntable => {
            let f = crate::place::nearest(u.yaw, u.pitch)[0];
            if u.shift { opposite(f) } else { f }
        }
        // HORIZONTAL_QUADRANT（传送带）：点侧面朝里；点上下面按点在哪个象限
        Tk::Conveyor(_) => {
            if horizontal(u.face) {
                opposite(u.face)
            } else {
                let (x, z) = (u.point.x - u.point.x.floor() - 0.5, u.point.z - u.point.z.floor() - 0.5);
                if x.abs() >= z.abs() {
                    if x < 0.0 { crate::place::W } else { crate::place::E }
                } else if z < 0.0 {
                    crate::place::N
                } else {
                    crate::place::S
                }
            }
        }
        _ => return None,
    })
}

/// 写上朝向。
pub(crate) fn face(id: BlockId, f: usize) -> BlockId {
    with(id, "facing", DIR_NAMES[f])
}
