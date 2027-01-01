//! 挖掘机 + 斗轮（ExcavatorLogic / BucketWheelLogic）、岩芯钻（SampleDrillBlockEntity）、岩芯样本（CoresampleItem）。
//!
//! 挖掘机：v[0] = 在挖，v[7] = 红石反相。斗轮（主方块）：items[0..8] = 8 个斗里装的（digStacks），
//! v[0] = 在转，v[1] = 转角（度；excavator_speed = 1.0，所以一直是整数），v[2] = 反着转（renderReverse）。
//! 岩芯钻（最下面那格）：v[0] = 进度 process，v[1] = 在钻，items[0] = 钻好的样本。
//!
//! 和原版的差别：挖挡路的方块用的是普通铁镐（这里没有附魔，原版是精准采集铁镐）。
//! 比较器：原版 ComparatorManager 没给位置，等于不输出，这里也不输出。

use super::ItemData;
use super::machine::Mb;
use super::mineral::{self, YIELD};
use crate::item::Stack;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// IEServerConfig.MACHINES：excavator_consumption / excavator_speed。
pub const CONSUMPTION: i64 = 4096;
pub const SPEED: i32 = 1;
pub const ENERGY: i64 = 64000;
pub const ENERGY_INPUTS: [IVec3; 3] = [IVec3::new(2, 0, 4), IVec3::new(2, 1, 4), IVec3::new(2, 2, 4)];
pub const REDSTONE: IVec3 = IVec3::new(0, 1, 5);
/// ITEM_OUTPUT (1,1,6) BACK。
pub const OUTPUT: (IVec3, IVec3) = (IVec3::new(1, 1, 6), IVec3::Z);
pub const WHEEL_CENTER: IVec3 = IVec3::new(1, 1, 1);

/// DIG_POSITIONS：轮心往下 4 格那一圈。
const DIG: [IVec3; 11] = [
    IVec3::new(1, -3, 1),
    IVec3::new(1, -3, 2),
    IVec3::new(1, -3, 3),
    IVec3::new(1, -3, 0),
    IVec3::new(1, -3, -1),
    IVec3::new(2, -3, 2),
    IVec3::new(0, -3, 2),
    IVec3::new(2, -3, 1),
    IVec3::new(0, -3, 1),
    IVec3::new(2, -3, 0),
    IVec3::new(0, -3, 0),
];

/// coredrill_time / coredrill_consumption。
pub const DRILL_TIME: i32 = 200;
pub const DRILL_CONSUMPTION: i64 = 40;
pub const DRILL_ENERGY: i64 = 8000;

fn horizontal_index(d: usize) -> usize {
    [crate::place::N, crate::place::E, crate::place::S, crate::place::W].iter().position(|&h| h == d).unwrap_or(0)
}

fn facing(id: BlockId) -> usize {
    crate::place::dir_named(reg().get(id, "facing").unwrap_or("north"))
}

impl Edits<'_> {
    /// 轮心那格的斗轮主方块。
    pub(crate) fn wheel_of(&self, m: IVec3, id: BlockId) -> Option<IVec3> {
        let c = self.mb_abs(m, id, WHEEL_CENTER)?;
        let w = self.get(c);
        (super::machine::mb_of(w) == Some(Mb::BucketWheel) && reg().is(w, "multiblockslave", "false")).then_some(c)
    }

    /// BucketWheelLogic.tickServer：在转就加转角。
    pub(crate) fn wheel_tick(&mut self, m: IVec3) {
        let t = self.tech(m);
        if t.v[0] != 0 {
            t.v[1] = (t.v[1] + SPEED) % 360;
            if self.lv.time % 20 == 0 {
                self.lv.mark(m);
            }
        }
    }

    /// ExcavatorLogic.tickServer。
    pub(crate) fn excavator_tick(&mut self, m: IVec3, id: BlockId) {
        let Some(w) = self.wheel_of(m, id) else { return };
        self.mb_prepare(w, Mb::BucketWheel);
        let active = self.tech(m).v[0] != 0;
        // adjustWheel：斗轮朝向逆时针转一下和挖掘机朝向不一样就反着转
        let wf = facing(self.get(w));
        let ccw = [crate::place::W, crate::place::N, crate::place::E, crate::place::S][horizontal_index(wf)];
        let reverse = (ccw != facing(id)) as i32;
        let wt = self.tech(w);
        wt.v[2] = reverse;
        if (wt.v[0] != 0) != active {
            wt.v[0] = active as i32;
            self.lv.mark(w);
        }
        let rot = self.tech(w).v[1];
        let target = (rot % 45 > 40).then(|| ((rot as f32 / 360.0 * 8.0).round() as usize) % 8);
        let now = if !self.mb_rs_enabled(m, id, Mb::Excavator.rs_ports()) {
            false
        } else {
            self.lv.ensure_veins(self.world, w.x, w.z);
            let vein = self.lv.random_vein(w.x, w.z);
            if self.tech(m).energy < CONSUMPTION {
                false
            } else {
                self.tech(m).energy -= CONSUMPTION;
                if let Some(target) = target {
                    self.excavator_dig(m, id, w, target, vein);
                }
                true
            }
        };
        if now != active {
            self.tech(m).v[0] = now as i32;
            self.lv.mark(m);
        }
    }

    fn excavator_dig(&mut self, m: IVec3, id: BlockId, w: IVec3, target: usize, vein: Option<usize>) {
        let down = (target + 4) % 8;
        let mut changed = false;
        if self.entity(w).items[down].is_none() {
            if let Some(s) = self.dig_in_the_way(m, id) {
                self.entity(w).items[down] = Some(s);
                changed = true;
            } else if let Some(v) = vein {
                if self.fill_bucket(m, id, w, down, v) {
                    changed = true;
                }
                // MineralVein.deplete
                let vein = &mut self.lv.veins[v];
                if !vein.depleted() {
                    vein.depletion += 1;
                }
            }
        }
        if let Some(s) = self.entity(w).items[target].take() {
            self.mb_drop_at(m, id, OUTPUT, s.clone());
            if let Some(b) = (s.id < world::blocks::ITEM_BASE).then_some(s.id) {
                // spawnParticles + oreDump
                let top = self.mb_abs_f(m, id, WHEEL_CENTER.as_dvec3() + DVec3::new(0.5, 2.5, 0.5)).unwrap_or(w.as_dvec3());
                self.lv.events.push(crate::level::Event::Bits { id: s.id, pos: top - DVec3::Y, count: 16 });
                let _ = b;
                let hopper = self.mb_abs_f(m, id, (WHEEL_CENTER + IVec3::new(-1, 1, 0)).as_dvec3() + 0.5).unwrap_or(w.as_dvec3());
                self.lv.sound_at(hopper, "immersiveengineering:ore_dump", 0.875, 1.0);
            }
            changed = true;
        }
        if changed {
            self.lv.mark(w);
        }
    }

    /// digBlocksInTheWay：轮子底下那一圈有挖得动的方块就先挖它。
    fn dig_in_the_way(&mut self, m: IVec3, id: BlockId) -> Option<Stack> {
        let pick = Stack::named("iron_pickaxe", 1);
        for d in DIG {
            let Some(q) = self.mb_abs(m, id, d) else { continue };
            let b = self.get(q);
            let blk = reg().block(b);
            if b == world::AIR || blk.hardness < 0.0 || crate::level::kind(b) == crate::level::Kind::Liquid {
                continue;
            }
            if !crate::rules::can_harvest(pick.clone(), b) {
                return None;
            }
            let mut drops = self.drops(q, b, pick);
            self.lv.events.push(crate::level::Event::Broke { pos: q, id: b });
            let left = self.leftover(b);
            self.set(q, left);
            if drops.is_empty() {
                return None;
            }
            let first = drops.remove(0);
            for s in drops {
                self.lv.events.push(crate::level::Event::Pop { pos: q, stack: s });
            }
            return Some(first);
        }
        None
    }

    /// fillBucket。
    fn fill_bucket(&mut self, m: IVec3, id: BlockId, w: IVec3, down: usize, v: usize) -> bool {
        let vein = &self.lv.veins[v];
        if vein.depleted() {
            return false;
        }
        let Some(mix) = mineral::mineral(&vein.mineral) else { return false };
        let fail = vein.fail_chance(w.x, w.z);
        let r = self.lv.float();
        let Some(ore) = mix.random_ore(r) else { return false };
        let got = if !(self.lv.float() < mix.fail) && !((self.lv.float() as f64) < fail) { Some(ore) } else { mix.random_spoil(self.lv.float()) };
        self.entity(w).items[down] = got.clone();
        if let Some(s) = got
            && let Some(b) = (s.id < world::blocks::ITEM_BASE).then_some(s.id)
        {
            let at = self.mb_abs_f(m, id, (WHEEL_CENTER - IVec3::Y * 3).as_dvec3() + 0.5).unwrap_or(w.as_dvec3());
            self.lv.sound_at(at, reg().block(b).sounds[0], 1.0, 1.0);
        }
        true
    }

    // ---------------- 岩芯钻 ----------------

    /// SampleDrillBlockEntity.tickServer（只在最下面那格，钻好了的不走）。
    pub(crate) fn drill_tick(&mut self, p: IVec3) -> bool {
        let be = self.entity(p);
        if be.items.is_empty() {
            be.items.push(None);
        }
        if be.items[0].is_some() {
            return true;
        }
        let powered = self.signal(p) > 0;
        let below = self.get(p - IVec3::Y) == world::AIR;
        let t = self.tech(p);
        let mut can = t.v[0] > 0 && t.v[0] < DRILL_TIME && t.energy >= DRILL_CONSUMPTION && !powered && !below;
        if can {
            t.energy -= DRILL_CONSUMPTION;
            t.v[0] += 1;
            if t.v[0] >= DRILL_TIME {
                t.v[0] = 0;
                can = false;
                let s = self.core_sample(p);
                self.entity(p).items[0] = Some(s);
            }
            self.lv.mark(p);
        }
        let t = self.tech(p);
        if (t.v[1] != 0) != can {
            t.v[1] = can as i32;
            self.lv.mark(p);
        }
        true
    }

    /// createCoreSample。
    fn core_sample(&mut self, p: IVec3) -> Stack {
        self.lv.ensure_veins(self.world, p.x, p.z);
        let info = self.lv.mineral_info(p.x, p.z);
        let total: i32 = info.iter().map(|x| x.1).sum();
        let veins = info
            .iter()
            .map(|&(i, w)| {
                let v = &self.lv.veins[i];
                (v.mineral.clone(), v.depletion, 1.0 - v.fail_chance(p.x, p.z), w as f64 / total as f64)
            })
            .collect();
        let d = ItemData::Coresample { x: p.x, z: p.z, time: self.lv.time, veins };
        Stack::named("coresample", 1).expect("coresample").with_tech(d)
    }

    /// SampleDrillBlockEntity.interact：有样本就给人；没在钻、电够就开钻。
    pub(crate) fn drill_use(&mut self, p: IVec3, h: &mut crate::uses::Hand) -> bool {
        let id = self.get(p);
        let base = p - IVec3::Y * reg().get(id, "part").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let be = self.entity(base);
        if be.items.is_empty() {
            be.items.push(None);
        }
        if let Some(s) = be.items[0].take() {
            h.give.push(s);
            self.lv.mark(base);
            return true;
        }
        let t = self.tech(base);
        if t.v[0] <= 0 {
            if t.energy >= DRILL_CONSUMPTION {
                t.v[0] = 1;
                self.lv.mark(base);
            }
            return true;
        }
        false
    }
}

impl Edits<'_> {
    /// CoresampleItem.useOn（潜行）：点的那格能换就放那，不然放在点的那面外面。
    pub(crate) fn coresample_place(&mut self, u: &crate::place::Use, h: &mut crate::uses::Hand) -> bool {
        let Some(held) = h.held.clone() else { return false };
        let Some(block) = reg().default_of("coresample") else { return false };
        let far = crate::collide::Aabb::new(DVec3::splat(-1e9), DVec3::splat(-1e9 + 0.1));
        let Some((p, state)) = self.plan(block, *u, &far) else { return false };
        self.set(p, state);
        let be = self.entity(p);
        be.items = vec![Some(Stack { count: 1, ..held })];
        self.lv.events.push(crate::level::Event::Placed { pos: p, id: state });
        h.spend();
        true
    }
}

/// 岩芯样本提示的一行（CoresampleItem.getCoresampleInfo）。
pub enum Line {
    /// 翻译键 + 参数；dark = 深灰（否则灰）。
    Key { key: &'static str, args: Vec<String>, dark: bool },
    /// "12.34% " + 矿种名（翻译键）。
    Mineral { pct: String, key: String },
    /// 原文。
    Text(String),
    /// 取样时间：desc.immersiveengineering.info.coresample.timestamp，参数是几段 (day/hour/minute 翻译键, 数)。
    Time(Vec<(&'static str, i64)>),
}

pub fn coresample_lines(d: &ItemData, now: u64) -> Vec<Line> {
    let ItemData::Coresample { x, z, time, veins } = d else { return Vec::new() };
    let mut out = Vec::new();
    if veins.is_empty() {
        out.push(Line::Key { key: "desc.immersiveengineering.info.coresample.noMineral", args: vec![], dark: false });
    }
    for (m, depletion, sat, pct) in veins {
        out.push(Line::Mineral { pct: format!("{:.2}% ", pct * 100.0), key: mineral::mineral_key(m) });
        out.push(Line::Key { key: "desc.immersiveengineering.info.coresample.saturation", args: vec![format!("{:.2}", sat * 100.0)], dark: true });
        let fail = mineral::mineral(m).map_or(0.0, |x| x.fail);
        let y = ((YIELD - depletion) as f32 * (1.0 - fail)) as i32;
        out.push(Line::Key { key: "desc.immersiveengineering.info.coresample.yield", args: vec![y.to_string()], dark: true });
    }
    out.push(Line::Text("Overworld".into()));
    out.push(Line::Key { key: "desc.immersiveengineering.info.coresample.pos", args: vec![x.to_string(), z.to_string()], dark: false });
    let dist = now as i64 - *time as i64;
    if dist < 0 {
        out.push(Line::Text("Somehow this sample is dated in the future...are you a time traveller?!".into()));
    } else {
        out.push(Line::Time(timestamp_dhm(dist)));
    }
    out
}

/// TimestampFormat.formatTimestamp(DHM)：按真实时间（20 刻一秒）分天、时、分；都不够就“0 分”。
pub fn timestamp_dhm(mut t: i64) -> Vec<(&'static str, i64)> {
    let mut out = Vec::new();
    for (k, cut) in [("day", 1728000), ("hour", 72000), ("minute", 1200)] {
        if t >= cut {
            out.push((k, t / cut));
            t %= cut;
        }
    }
    if out.is_empty() {
        out.push(("minute", 0));
    }
    out
}
