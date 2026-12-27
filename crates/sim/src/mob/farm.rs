//! 农夫琐事2 的动物那一半：牛猪羊鸡怕生、要喂、会饿、会拉，挤奶、下蛋、拱松露；夜里狼和狐狸来偷；牧羊杖和牧羊犬。
//! 数值固定用它的“超级琐事”档。老鼠、麻雀、稻草人在 pest.rs。
//!
//! 后端和原模组不一样：
//! - 饿、产奶、下蛋都是“还剩多少刻”的倒计时，动物想事情的时候顺手减，不单独每刻查；
//! - 找饲料、找窝、找庄稼要看一大片方块，所有动物合起来一刻最多看一次（Mobs::scan）；
//! - 地上的桶在牛肚子下面时不是实体，只是 Mobs.pails 里的一项。

use super::{Act, Env, Event, Kind, Land, Mob, Mobs, Used, flag, path};
use crate::collide::{Aabb, Blocks};
use crate::farm::{self, CHICKEN_FULL, HUNGER, SEEDS, STARVE};
use crate::level::{self, View};
use crate::place::{base, num, with, withb};
use glam::{DVec3, IVec3};
use world::blocks::reg;
use world::{AIR, BlockId};

const FULL: u8 = 10;
/// 挤完一轮要等多久、一轮几份。
const MILKING: u16 = 24000;
const ROUND: u8 = 3;
const SPILL: f32 = 0.15;
const TRUFFLE: u16 = 36000;
const TRUFFLE_ODDS: f32 = 0.12;
/// 吃饱的狼、狐狸多久不再打猎。
pub(super) const SATED: u16 = 18000;

/// 一只动物过日子的账。上半截进存档。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Care {
    pub food: u8,
    /// 体况 −3（消瘦）..3（膘肥体壮）。
    pub body: i8,
    /// 还要多久饿一次、饿着掉一次血、又能挤奶、下一个蛋、拱一次松露。
    pub hunger: u16,
    pub starve: u16,
    pub milk: u16,
    /// 这一轮已经挤了几份。
    pub taken: u8,
    pub egg: u16,
    pub truffle: u16,

    /// 吃东西的动作（40 → 0）。
    pub anim: u8,
    /// 正在忙的那一格，走了多久、已经吃 / 啄 / 翻了多久还剩多久。
    pub(super) spot: Option<IVec3>,
    pub(super) way: u16,
    pub(super) chew: u16,
    /// 过多久再找下一回。
    pub(super) seek: u16,
    /// 看中了地上的哪件东西，过多久再看一遍地上。
    bite: Option<DVec3>,
    sniff: u16,
    /// 发火前的警告、下次吼叫。
    warn: u8,
    roar: u8,
    /// 牧羊犬干完活往回走；麻雀飞到半路以后落在哪。
    pub(super) back: bool,
    pub(super) perch: Option<DVec3>,
}

impl Default for Care {
    fn default() -> Self {
        Self {
            food: 0,
            body: 0,
            hunger: HUNGER as u16,
            starve: STARVE as u16,
            milk: 0,
            taken: 0,
            egg: 0,
            truffle: 0,
            anim: 0,
            spot: None,
            way: 0,
            chew: 0,
            seek: 0,
            bite: None,
            sniff: 0,
            warn: 0,
            roar: 0,
            back: false,
            perch: None,
        }
    }
}

impl Kind {
    /// 要照顾的农场动物。
    pub fn farm(self) -> bool {
        matches!(self, Kind::Cow | Kind::Pig | Kind::Sheep | Kind::Chicken)
    }
    /// 最多多饱。
    pub fn full(self) -> u8 {
        if self == Kind::Chicken { CHICKEN_FULL as u8 } else { FULL }
    }
    /// 喂一口、饿一次各多少。
    fn bite(self) -> u8 {
        if self == Kind::Chicken { 1 } else { 2 }
    }
}

impl Mob {
    /// 养熟了的农场动物。
    pub fn trusted(&self) -> bool {
        self.kind.farm() && self.has(flag::TRUST)
    }
    /// 会饿的：养熟了的成年。
    pub fn kept(&self) -> bool {
        self.trusted() && !self.baby()
    }
    pub fn robust(&self) -> bool {
        self.kept() && self.care.body >= 3
    }
    pub fn thin(&self) -> bool {
        self.kept() && self.care.body <= -3
    }
    /// 认生的成年农场动物。
    fn wary(&self) -> bool {
        self.kind.farm() && !self.baby() && !self.has(flag::TRUST)
    }
    pub fn trust(&mut self) {
        self.set(flag::TRUST | flag::KEEP, true);
        (self.care.food, self.care.hunger, self.care.starve) = (self.kind.full(), HUNGER as u16, STARVE as u16);
    }
    pub(super) fn nourish(&mut self, n: u8) {
        if self.kept() {
            self.care.food = (self.care.food + n).min(self.kind.full());
            self.care.starve = STARVE as u16;
        }
    }
    /// 这一轮还能挤几份。
    pub fn milk_left(&self) -> u8 {
        if self.kept() && self.care.food >= FULL && self.care.milk == 0 { ROUND - self.care.taken.min(2) } else { 0 }
    }
}

/// 放在牛肚子下面的奶桶。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pail {
    /// 和飞着的东西一起数；0 = 刚放下，下一刻才编。
    pub id: u32,
    pub pos: DVec3,
    pub old: DVec3,
    pub fall: f64,
    /// 几份奶。
    pub milk: u8,
    /// 踢翻了多少刻（0 = 没翻）。
    pub spilt: u16,
}

impl Pail {
    pub fn new(pos: DVec3, milk: u8) -> Self {
        Self { id: 0, pos, old: pos, fall: 0.0, milk, spilt: 0 }
    }
    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, 0.5, 0.5)
    }
    fn room(&self) -> bool {
        self.spilt == 0 && self.milk < 3
    }
}

/// 一圈圈往外找第一个合适的格子。
pub(super) fn nearest(c: IVec3, r: i32, y: std::ops::RangeInclusive<i32>, good: &dyn Fn(IVec3) -> bool) -> Option<IVec3> {
    for k in 0..=r {
        for dx in -k..=k {
            let step = if dx.abs() == k { 1 } else { (2 * k).max(1) };
            let mut dz = -k;
            while dz <= k {
                for dy in y.clone() {
                    let p = c + IVec3::new(dx, dy, dz);
                    if good(p) {
                        return Some(p);
                    }
                }
                dz += step as i32;
            }
        }
    }
    None
}

/// 这格上面中间能不能放东西。
fn holds(id: BlockId) -> bool {
    reg().collision(id).iter().any(|b| b[4] >= 0.999 && b[4] <= 1.001 && b[0] <= 0.4375 && b[3] >= 0.5625 && b[2] <= 0.4375 && b[5] >= 0.5625)
}

fn free(id: BlockId) -> bool {
    id == AIR || reg().state(id).flag(world::blocks::flag::REPLACEABLE) && reg().state(id).fluid == 0
}

/// 站在 p 旁边（或者上面）的哪一格够得着它。
pub(super) fn beside(w: &Land<impl View>, kind: Kind, from: DVec3, p: IVec3, top: bool) -> Option<IVec3> {
    let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y];
    let ok = around[..if top { 5 } else { 4 }].iter().map(|d| p + *d).filter(|q| path::stands(w, kind, *q));
    ok.min_by(|a, b| a.as_dvec3().distance_squared(from).total_cmp(&b.as_dvec3().distance_squared(from)))
}

pub(super) fn foot(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

impl Mobs {
    pub(super) fn note(&mut self, key: &'static str, args: Vec<String>) {
        self.out.events.push(Event::Note { key, args });
    }
    pub(super) fn tip(&mut self, key: &'static str) {
        self.out.events.push(Event::Tip { key, pos: None });
    }

    /// 要看一大片方块之前先问：这一刻还轮得到吗。
    pub(super) fn scan(&mut self) -> bool {
        self.scanned != self.tick && {
            self.scanned = self.tick;
            true
        }
    }

    /// 认生的这会儿躲多远；None = 不躲。
    pub(super) fn wary_range(&self, env: &Env, m: &Mob) -> Option<f64> {
        if !self.ranch || !m.wary() || env.staff || m.leash.is_some() {
            return None;
        }
        let food = [env.held, env.off].into_iter().flatten().any(|h| m.kind.spec().food.contains(&h));
        match (env.sneaking, food) {
            (true, true) => None,
            (true, false) => Some(3.0),
            _ => Some(12.0),
        }
    }

    /// 饿、掉膘、拉、拱松露。只有养熟的成年才算。
    pub(super) fn needs(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) {
        let full = m.kind.full();
        if !m.kept() {
            if m.trusted() {
                m.care.food = full;
            }
            return;
        }
        let c = &mut m.care;
        c.milk = c.milk.saturating_sub(step);
        c.truffle = c.truffle.saturating_sub(step);
        c.hunger = c.hunger.saturating_sub(step);
        if c.hunger == 0 {
            c.hunger = HUNGER as u16;
            let was = c.food;
            c.food = c.food.saturating_sub(m.kind.bite());
            if m.kind != Kind::Chicken {
                c.body = match c.food {
                    8.. => (c.body + 1).min(3),
                    0..=2 => (c.body - 2).max(-3),
                    3..=4 => (c.body - 1).max(-3),
                    _ => c.body,
                };
            }
            if c.food < was {
                self.dung(w, m);
            }
        }
        if m.care.food == 0 {
            m.care.starve = m.care.starve.saturating_sub(step);
            if m.care.starve == 0 {
                m.care.starve = STARVE as u16;
                self.wound(w.0, m, crate::vitals::Cause::Starve, 2.0);
            }
        } else {
            m.care.starve = STARVE as u16;
        }
        if m.kind == Kind::Pig && m.care.truffle == 0 && m.robust() && m.on_ground {
            let c = m.cell();
            let soil = ["grass_block", "dirt", "coarse_dirt", "rooted_dirt", "podzol", "mud", "muddy_mangrove_roots"];
            if soil.contains(&reg().block(w.block(c.x, c.y - 1, c.z)).name) {
                (m.care.truffle, m.care.anim) = (TRUFFLE, 40);
                let pitch = 0.85 + self.f() * 0.2;
                self.out.cry(m.pos, "block.rooted_dirt.break", 0.7, pitch);
                if self.f() < TRUFFLE_ODDS {
                    self.out.drop(m.pos, "truffle", 1);
                    self.out.events.push(Event::Puff { kind: "composter", pos: m.pos + DVec3::Y * 0.15, spread: DVec3::new(0.35, 0.08, 0.35), count: 10 });
                }
            }
        }
    }

    /// 在脚下拉一坨：地方合适就是方块，不合适掉成物品。
    fn dung(&mut self, w: &Land<impl View>, m: &Mob) {
        let c = m.cell();
        let (id, below) = (w.block(c.x, c.y, c.z), w.block(c.x, c.y - 1, c.z));
        let r = reg();
        let name = r.block(id).name;
        let water = crate::fluid::fluid_of(id).is_some_and(|f| f.water() && f.source);
        let soft = id == AIR
            || water
            || name != "dung_block" && (r.state(id).flag(world::blocks::flag::REPLACEABLE) && r.state(id).fluid == 0 || r.tag(id, "crops") || r.tag(id, "flowers") || r.tag(id, "saplings"))
            || matches!(name, "cobweb" | "torch" | "wall_torch" | "soul_torch" | "soul_wall_torch" | "redstone_torch" | "redstone_wall_torch");
        if soft && (holds(below) || level::kind(below) == level::Kind::Farmland) {
            self.out.blocks.push((c.to_array(), withb(withb(base("dung_block"), "waterlogged", water), "natural", true)));
        } else {
            self.out.drop(m.pos, "dung_block", 1);
        }
    }

    /// 牛被惹火了：先瞪一秒，再追着顶。返回 true = 在忙这个。
    pub(super) fn rage(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16, away: f64) -> bool {
        if m.kind != Kind::Cow || m.target != env.who {
            return false;
        }
        if m.has(flag::TRUST) || m.baby() || !self.can_hit(env) || away > 24.0 || m.grudge == 0 {
            m.target = 0;
            m.stop();
            return false;
        }
        (m.act, m.eat) = (Act::Fight, 0);
        let (yaw, pitch) = super::brain::facing(env.pos - m.pos);
        self.face(m, yaw, pitch, step);
        if m.care.warn > 0 {
            m.care.warn = m.care.warn.saturating_sub(step as u8);
            m.stop();
            return true;
        }
        m.care.roar = m.care.roar.saturating_sub(step as u8);
        if m.care.roar == 0 {
            m.care.roar = 40;
            let pitch = 1.45 + self.f() * 0.2;
            self.out.cry(m.pos, "entity.cow.ambient", 1.0, pitch);
        }
        let reach = m.width() * 2.0 + 0.6;
        if away > reach {
            self.go(w, m, env.pos, (0.34 / m.kind.spec().speed).clamp(0.8, 2.0), true);
            m.set(flag::RUN, true);
        } else {
            m.stop();
            if m.cooldown == 0 {
                m.cooldown = 20;
                self.out.hits.push((Kind::Cow, 5.0, m.pos, env.who));
            }
        }
        true
    }

    /// 找东西吃、找窝、啃草。返回 true = 在忙。
    pub(super) fn chores(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        if !m.kind.farm() || m.baby() {
            return false;
        }
        let kept = m.kept();
        let hungry = kept && m.care.food < m.kind.full();
        m.care.seek = m.care.seek.saturating_sub(step);
        // 鸡捡种子（野的吃了就认人）、羊捡小麦
        let found = match m.kind {
            Kind::Chicken if hungry || !kept => self.nibble(w, m, step, &|n| SEEDS.contains(&n), (20, 20), 1.0, 1.15),
            Kind::Sheep if hungry => self.nibble(w, m, step, &|n| n == "wheat", (80, 160), 1.5, 1.1),
            _ => Nibble::None,
        };
        match found {
            Nibble::Ate => {
                if kept {
                    m.nourish(m.kind.bite());
                } else {
                    m.trust();
                }
                m.care.anim = 40;
                return true;
            }
            Nibble::Busy => return true,
            Nibble::None => {}
        }
        if kept && (hungry || m.kind == Kind::Sheep && m.has(flag::SHEARED)) {
            if m.care.spot.is_some() {
                if self.dine(w, m, step) {
                    return true;
                }
            } else if m.care.seek == 0 && self.scan() {
                let want = fodder(m.kind);
                let get = |p: IVec3| w.block(p.x, p.y, p.z);
                let c = m.cell();
                m.care.spot = nearest(c, 10, -2..=2, &|p| eatable(get(p), want) && beside(w, m.kind, m.pos, p, false).is_some());
                (m.care.way, m.care.chew, m.care.seek) = (0, 0, if m.care.spot.is_some() { 100 } else { 200 });
            }
        } else {
            m.care.spot = None;
        }
        if m.kind == Kind::Chicken && self.roost(w, m, step) {
            return true;
        }
        // 牛饿了啃草
        if m.kind == Kind::Cow && kept && m.care.food < 5 && m.on_ground && m.care.seek % 100 < step {
            let c = m.cell();
            if reg().block(w.block(c.x, c.y - 1, c.z)).name == "grass_block" {
                m.stop();
                (m.eat, m.care.anim) = (40, 40);
                return true;
            }
        }
        false
    }

    /// 走到饲料旁边，嚼两秒，吃掉。
    fn dine(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        let want = fodder(m.kind);
        let get = |p: IVec3| w.block(p.x, p.y, p.z);
        let p = m.care.spot.unwrap();
        let bale = reg().block(get(p)).name == "hay_block";
        let side = beside(w, m.kind, m.pos, p, false);
        let (true, Some(side), true) = (eatable(get(p), want), side, m.care.way < 200) else {
            m.care.spot = None;
            m.stop();
            return false;
        };
        m.act = Act::Follow;
        if m.pos.distance_squared(foot(if bale { side } else { p })) > 2.5 {
            m.care.way += step;
            m.care.chew = 0;
            self.go(w, m, foot(side), 1.1, true);
            return true;
        }
        m.stop();
        if m.care.chew == 0 {
            (m.care.chew, m.care.anim) = (40, 40);
        }
        let (yaw, pitch) = super::brain::facing(p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5) - m.pos - DVec3::Y * m.height() * 0.85);
        self.face(m, yaw, pitch, step);
        m.care.chew = m.care.chew.saturating_sub(step);
        if m.care.chew > 0 {
            return true;
        }
        let was = m.care.food >= m.kind.full();
        if bale {
            self.out.events.push(Event::Broke { pos: p, id: get(p) });
            self.out.blocks.push((p.to_array(), AIR));
            m.nourish(FULL);
        } else if let Some((q, id)) = farm::serving(&get, p, want) {
            self.out.blocks.push((q.to_array(), id));
            m.nourish(m.kind.bite());
        }
        if was && m.kind == Kind::Sheep {
            m.set(flag::SHEARED, false);
        }
        let pitch = 0.9 + self.f() * 0.2;
        self.out.cry(m.pos, "entity.generic.eat", 0.8, pitch);
        m.care.spot = None;
        true
    }

    /// 快下蛋了：找个干草块当窝。
    fn roost(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        if m.care.egg == 0 || m.care.egg > 200 || !m.has(flag::KEEP) {
            m.care.perch = None;
            return false;
        }
        let nest = |p: IVec3| reg().block(w.block(p.x, p.y - 1, p.z)).name == "hay_block" && free(w.block(p.x, p.y, p.z));
        let at = m.care.perch.map(|p| p.floor().as_ivec3()).filter(|p| nest(*p));
        if at.is_none() && (self.tick + m.id as u64) % 40 < step as u64 && self.scan() {
            m.care.perch = nearest(m.cell(), 8, -2..=2, &nest).map(foot);
        }
        let Some(p) = m.care.perch else { return false };
        if m.pos.distance_squared(p + DVec3::Y * 0.5) > 0.6 {
            m.act = Act::Follow;
            self.go(w, m, p, 1.05, true);
        } else {
            m.stop();
        }
        true
    }

    /// 到时候了：把蛋下在脚下。没地方就过一会再试。
    pub(super) fn lay(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if m.baby() || !m.has(flag::KEEP) {
            return;
        }
        if m.care.egg == 0 {
            m.care.egg = 18000 + self.n(18001) as u16;
        }
        m.care.egg -= 1;
        if m.care.egg > 0 {
            return;
        }
        m.care.egg = 20;
        let c = m.cell();
        let (id, below) = (w.block(c.x, c.y, c.z), w.block(c.x, c.y - 1, c.z));
        let new = if level::kind(id) == level::Kind::LaidEgg && num(id, "eggs") < 4 {
            with(id, "eggs", &(num(id, "eggs") + 1).to_string())
        } else if free(id) && holds(below) {
            base("laid_chicken_egg")
        } else {
            return;
        };
        self.out.blocks.push((c.to_array(), new));
        let pitch = 0.95 + self.f() * 0.1;
        self.out.cry(m.pos, "entity.chicken.egg", 1.0, pitch);
        m.care.egg = 18000 + self.n(18001) as u16;
    }

    /// 看看地上有没有想吃的，走过去吃掉一个。
    pub(super) fn nibble(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16, good: &dyn Fn(&str) -> bool, every: (u32, u32), reach: f64, pace: f32) -> Nibble {
        m.care.sniff = m.care.sniff.saturating_sub(step);
        if self.crumbs.is_empty() {
            m.care.bite = None;
            return Nibble::None;
        }
        let near = |list: &[(DVec3, &'static str)], c: DVec3, r: DVec3| {
            let mut best = (f64::MAX, None);
            for (i, (p, n)) in list.iter().enumerate() {
                let d = (*p - c).abs();
                if d.cmple(r).all() && good(n) && d.length_squared() < best.0 {
                    best = (d.length_squared(), Some(i));
                }
            }
            best.1
        };
        if m.care.bite.is_none() {
            if m.care.sniff > 0 {
                return Nibble::None;
            }
            m.care.sniff = self.between(every.0, every.1) as u16;
            let Some(i) = near(&self.crumbs, m.pos, DVec3::new(8.0, 3.0, 8.0)) else { return Nibble::None };
            (m.care.bite, m.care.way) = (Some(self.crumbs[i].0), 0);
        }
        let at = m.care.bite.unwrap();
        // 东西可能被挪动、捡走了
        let Some(i) = near(&self.crumbs, at, DVec3::splat(1.0)) else {
            m.care.bite = None;
            return Nibble::None;
        };
        let (p, name) = self.crumbs[i];
        m.act = Act::Follow;
        m.care.way += step;
        if m.pos.distance_squared(p) <= reach.max(1.25) {
            self.out.eaten.push((p, name));
            self.crumbs.swap_remove(i);
            m.stop();
            (m.care.bite, m.care.way) = (None, 0);
            let pitch = 0.9 + self.f() * 0.2;
            self.out.cry(m.pos, "entity.generic.eat", 0.8, pitch);
            return Nibble::Ate;
        }
        self.go(w, m, p, pace, true);
        if m.goal.is_none() && m.care.way > 20 || m.care.way > 300 {
            (m.care.bite, m.care.sniff, m.care.way) = (None, 100, 0);
            return Nibble::None;
        }
        Nibble::Busy
    }

    /// 玩家对农场动物做的事：喂、挤奶、放桶。None = 不归这里管。
    pub(super) fn tend(&mut self, i: usize, h: &'static str, env: &Env, get: &dyn Fn(IVec3) -> BlockId) -> Option<Used> {
        let m = &self.list[i];
        let (kind, pos, baby, kept) = (m.kind, m.pos, m.baby(), m.kept());
        if !kind.farm() || baby {
            if kind.farm() && kind.spec().food.contains(&h) {
                self.list[i].care.anim = 40;
            }
            return None;
        }
        if kind == Kind::Chicken && h == "chicken_cage" && kept {
            let m = &mut self.list[i];
            m.death = 20;
            return Some(Used::Cage(farm::cage_tag(m.care.food as u16, m.health)));
        }
        if kind == Kind::Cow
            && let Some(u) = self.milk(i, h, env, get)
        {
            return Some(u);
        }
        if !kind.spec().food.contains(&h) {
            return None;
        }
        let pitch = 0.9 + self.f() * 0.2;
        let m = &mut self.list[i];
        if kept && m.care.food >= kind.full() {
            if kind == Kind::Chicken {
                self.note("farm.msg.chicken_breeding_blocked", Vec::new());
                return Some(Used::Done);
            }
            m.care.anim = 40;
            return None; // 喂饱了的照常求偶
        }
        m.care.anim = 40;
        if kept {
            m.nourish(kind.bite());
            self.tip("farm.msg.first_breeding_care");
        } else {
            m.trust();
            m.target = 0;
            m.stop();
            self.tip("farm.msg.first_trusted_animal");
            self.tip(match kind {
                Kind::Pig => "farm.msg.first_trusted_pig",
                Kind::Cow => "farm.msg.first_trusted_cow",
                Kind::Sheep => "farm.msg.first_trusted_sheep",
                _ => "farm.msg.first_chicken_cage",
            });
        }
        self.out.cry(pos, "entity.generic.eat", 0.8, pitch);
        Some(Used::Spend)
    }

    fn pail_under(&self, m: &Mob) -> Option<usize> {
        let b = m.bbox().inflate(DVec3::splat(0.15));
        self.pails.iter().position(|p| p.bbox().intersects(&b))
    }

    /// 对牛：放桶、拿桶、装瓶、挤奶。
    fn milk(&mut self, i: usize, h: &'static str, env: &Env, get: &dyn Fn(IVec3) -> BlockId) -> Option<Used> {
        let m = &self.list[i];
        let (pos, under) = (m.pos, self.pail_under(m));
        let room = matches!(h, "bucket" | "partial_milk_bucket_1" | "partial_milk_bucket_2");
        if env.sneaking && room {
            if under.is_some() || !m.on_ground {
                return Some(Used::Done);
            }
            self.pails.push(Pail::new(pos, farm::bucket_of(h).map_or(0, |b| b.1 as u8)));
            self.out.cry(pos, "block.lantern.place", 0.7, 1.3);
            return Some(Used::Spend);
        }
        if (env.sneaking && h.is_empty() || matches!(h, "glass_bottle" | "milk_bottle"))
            && let Some(k) = under
        {
            match self.use_pail(k, h, env.sneaking) {
                Used::Pass => {}
                u => return Some(u),
            }
        }
        if !h.is_empty() && h != "bucket" {
            return None;
        }
        // 从这儿往下都算“在挤奶”
        let fair = self.can_hit(env);
        let m = &mut self.list[i];
        if !m.kept() {
            if fair {
                (m.target, m.grudge, m.care.warn, m.care.roar) = (env.who, 420, 20, 0);
                m.set(flag::KEEP, true);
                self.out.cry(pos, "entity.cow.hurt", 0.4, 1.0);
                self.note("farm.msg.cow_milk_wild_warning", Vec::new());
            }
            return Some(Used::Done);
        }
        let problem = if m.care.food < FULL {
            "farm.msg.cow_milk_needs_feeding"
        } else if m.care.milk > 0 {
            "farm.msg.cow_milk_cooldown"
        } else if !h.is_empty() {
            "farm.msg.cow_milk_place_bucket"
        } else {
            ""
        };
        if !problem.is_empty() {
            self.note(problem, Vec::new());
            return Some(Used::Done);
        }
        // 桶：牛肚子下面的，或者摆在地上正好在牛底下的
        let bbox = m.bbox();
        let c = m.cell();
        let block = (-1..=1).flat_map(|x| (-1..=1).map(move |z| c + IVec3::new(x, 0, z))).find(|p| {
            let q = p.as_dvec3() + 0.5;
            q.x > bbox.min.x && q.x < bbox.max.x && q.z > bbox.min.z && q.z < bbox.max.z && farm::placed(get(*p)).is_some_and(|(what, n)| n == 0 || what == "milk" && n < 3)
        });
        let pail = under.filter(|&k| self.pails[k].room());
        let have = match (pail, block) {
            (Some(k), _) => {
                self.pails[k].milk += 1;
                self.pails[k].milk
            }
            (None, Some(p)) if under.is_none() => farm::placed(get(p)).unwrap().1 as u8 + 1,
            _ => {
                self.note("farm.msg.cow_milk_needs_bucket", Vec::new());
                return Some(Used::Done);
            }
        };
        m.care.taken += 1;
        if m.care.taken >= ROUND {
            (m.care.taken, m.care.milk) = (0, MILKING);
        }
        let left = m.milk_left();
        if self.f() < SPILL {
            match (pail, block) {
                (Some(k), _) => (self.pails[k].milk, self.pails[k].spilt) = (0, 1),
                (_, Some(p)) => {
                    self.out.blocks.push((p.to_array(), AIR));
                    self.pails.push(Pail { spilt: 1, ..Pail::new(foot(p), 0) });
                }
                _ => {}
            }
            let m = &mut self.list[i];
            if m.pos.distance_squared(env.pos) <= 9.0 && env.prey {
                self.out.hits.push((Kind::Cow, 2.0, pos, env.who));
            }
            let d = (m.pos - env.pos).with_y(0.0).try_normalize().unwrap_or(DVec3::X);
            m.order = Some((m.pos + d * 4.0, 1.25));
            (m.vel.x, m.vel.z) = (d.x * 0.22, d.z * 0.22);
            if m.on_ground {
                (m.vel.y, m.on_ground) = (0.42, false);
            }
            self.out.cry(pos, "entity.cow.hurt", 0.4, 1.0);
            self.note("farm.msg.cow_milk_spilled", Vec::new());
            return Some(Used::Done);
        }
        if pail.is_none()
            && let Some(p) = block
        {
            self.out.blocks.push((p.to_array(), farm::placed_id("milk", have as u32)));
        }
        self.out.cry(pos, "entity.cow.milk", 0.7, 1.0);
        if left == 0 {
            self.note("farm.msg.cow_milk_round_finished", Vec::new());
        } else {
            self.note("farm.msg.cow_milk_serving", vec![have.to_string(), "3".into(), left.to_string()]);
        }
        Some(Used::Done)
    }

    /// 右键牛肚子下面的桶。
    pub fn use_pail(&mut self, k: usize, h: &str, sneaking: bool) -> Used {
        let p = self.pails[k];
        match h {
            "" if sneaking => {
                self.pails.swap_remove(k);
                self.out.cry(p.pos, "block.lantern.break", 0.5, 1.3);
                Used::Give(farm::bucket_name("milk", p.milk as u32))
            }
            "glass_bottle" if p.milk > 0 => {
                self.pails[k].milk -= 1;
                self.out.cry(p.pos, "item.bottle.fill", 0.7, 1.0);
                Used::Trade("milk_bottle")
            }
            "milk_bottle" if p.room() => {
                self.pails[k].milk += 1;
                self.out.cry(p.pos, "item.bottle.empty", 0.7, 1.0);
                Used::Trade("glass_bottle")
            }
            _ => Used::Pass,
        }
    }

    /// 打掉桶：连奶一起掉出来。
    pub fn hit_pail(&mut self, k: usize) {
        let p = self.pails.swap_remove(k);
        self.out.drop(p.pos + DVec3::Y * 0.1, farm::bucket_name("milk", p.milk as u32), 1);
    }

    pub fn pick_pail(&self, from: DVec3, dir: DVec3, range: f64) -> Option<(usize, f64)> {
        let hit = |p: &Pail| p.bbox().ray(from, from + dir * range).map(|k| k * range);
        self.pails.iter().enumerate().filter_map(|(i, p)| Some((i, hit(p)?))).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub(super) fn tick_pails(&mut self, w: &Land<impl View>) {
        for p in &mut self.pails {
            if p.id == 0 {
                p.id = self.next_shot;
                self.next_shot += 1;
            }
            p.old = p.pos;
            if p.spilt > 0 {
                p.spilt = p.spilt.saturating_add(1);
            }
            let c = (p.pos - DVec3::Y * 0.01).floor().as_ivec3();
            if !w.column_loaded(c.x, c.z) {
                continue;
            }
            let top = w.collision_top(c.x, c.y, c.z).map(|t| c.y as f64 + t as f64);
            if top.is_some_and(|t| p.pos.y - t < 0.01 && p.pos.y - t > -0.6) {
                p.fall = 0.0;
                continue;
            }
            p.fall = (p.fall + 0.04) * 0.98;
            let floor = top.filter(|t| *t <= p.pos.y).unwrap_or(f64::MIN);
            p.pos.y = (p.pos.y - p.fall).max(floor);
        }
        self.pails.retain(|p| p.pos.y > w.height().void());
    }

    // ---------------- 牧羊 ----------------

    /// 右键牧羊杖：附近自己的狗开始 / 停止牧羊。
    pub fn toggle_herding(&mut self, env: &Env) {
        let near = |m: &Mob| {
            let d = (m.pos - env.pos).abs();
            m.alive() && d.x < 32.5 && d.y < 13.0 && d.z < 32.5
        };
        let dogs: Vec<usize> = (0..self.list.len()).filter(|&i| self.list[i].kind == Kind::Wolf && self.owned_by(&self.list[i], env.who) && near(&self.list[i])).collect();
        if dogs.is_empty() {
            return self.note("farm.msg.herding_no_dogs", Vec::new());
        }
        let busy = dogs.iter().any(|&i| self.list[i].has(flag::HERD));
        if !busy && !self.list.iter().any(|m| m.kind == Kind::Sheep && near(m)) {
            return self.note("farm.msg.herding_no_sheep", Vec::new());
        }
        for &i in &dogs {
            let m = &mut self.list[i];
            m.set(flag::HERD, !busy);
            (m.care.way, m.care.chew, m.care.seek, m.care.back) = (0, 0, 0, false);
            if busy {
                m.stop();
            } else {
                m.set(flag::SIT, false);
            }
        }
        self.note(if busy { "farm.msg.herding_nearby_off" } else { "farm.msg.herding_nearby_on" }, vec![dogs.len().to_string()]);
        self.out.cry(env.pos, "block.note_block.flute", 0.9, if busy { 0.8 } else { 1.2 });
    }

    /// 拿着牧羊杖：身边的羊群收拢。
    pub(super) fn tighten(&mut self, env: &Env) {
        let flock: Vec<usize> = (0..self.list.len())
            .filter(|&i| {
                let m = &self.list[i];
                let d = (m.pos - env.pos).abs();
                m.kind == Kind::Sheep && m.alive() && d.x < 16.5 && d.y < 8.5 && d.z < 16.5
            })
            .collect();
        if flock.len() < 2 {
            return;
        }
        let n = flock.len() as f64;
        let center = flock.iter().map(|&i| self.list[i].pos).sum::<DVec3>() / n;
        let radius = 1.5 + n.sqrt() * 0.35;
        for &i in &flock {
            let m = &mut self.list[i];
            if m.pos.distance_squared(env.pos) <= 20.25 {
                m.order = steer(m.pos, env.pos, center);
            } else if (m.pos - center).with_y(0.0).length() > radius {
                let a = (m.id as usize % flock.len()) as f64 * std::f64::consts::TAU / n;
                m.order = Some((center + DVec3::new(a.cos(), 0.0, a.sin()) * radius * 0.6, 1.15));
            }
        }
    }

    /// 牧羊犬：绕到最外面那只羊的外侧，把它往中间赶。
    pub(super) fn shepherd(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16, away: f64) -> bool {
        if !m.has(flag::HERD) || !self.owned_by(m, env.who) || m.target != 0 || !env.seen {
            return false;
        }
        m.act = Act::Follow;
        let flat = |a: DVec3, b: DVec3| (a - b).with_y(0.0).length();
        m.care.way = m.care.way.saturating_add(step);
        if m.care.way >= 1200 || flat(m.pos, env.pos) > 48.0 {
            m.care.back = true;
        }
        if m.care.back {
            if away <= 3.0 {
                m.set(flag::HERD, false);
                m.stop();
                self.note("farm.msg.herding_returned", vec!["@entity.minecraft.wolf".into()]);
            } else {
                self.go(w, m, env.pos, 1.25, true);
            }
            return true;
        }
        let flock: Vec<(usize, DVec3)> = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                let d = (o.pos - env.pos).abs();
                o.kind == Kind::Sheep && o.alive() && d.x < 30.5 && d.y < 8.5 && d.z < 30.5
            })
            .map(|(i, o)| (i, o.pos))
            .collect();
        if flock.len() < 2 {
            m.care.seek += step;
            m.care.back = m.care.seek >= 80;
            return true;
        }
        m.care.seek = 0;
        let n = flock.len() as f64;
        let center = flock.iter().map(|f| f.1).sum::<DVec3>() / n;
        let far = flock.iter().max_by(|a, b| flat(a.1, center).total_cmp(&flat(b.1, center))).unwrap().1;
        if flat(far, center) <= 1.8 + n.sqrt() * 0.7 {
            m.stop();
            m.care.chew += step;
            m.care.back = m.care.chew >= 60;
            return true;
        }
        m.care.chew = 0;
        let out = (far - center).with_y(0.0).normalize_or_zero();
        if flat(m.pos, far + out * 3.5) > 1.5 {
            self.go(w, m, far + out * 3.5, 1.25, true);
        } else {
            self.go(w, m, far + out * 1.1, 1.05, true);
        }
        m.set(flag::RUN, true);
        if m.care.way % 4 < step {
            for &(i, p) in &flock {
                if p.distance_squared(m.pos) <= 20.25 {
                    self.list[i].order = steer(p, m.pos, center);
                }
            }
            if m.care.way % 40 < step && self.n(3) == 0 {
                self.out.cry(m.pos, "entity.wolf.ambient", 0.4, 1.0);
            }
        }
        true
    }

    /// 羊挨打了：附近在牧羊的狗都扑上去。
    pub(super) fn rally(&mut self, victim: DVec3, foe: u32) {
        for d in &mut self.list {
            let o = (d.pos - victim).abs();
            if d.id != foe && d.kind == Kind::Wolf && d.alive() && d.has(flag::HERD) && o.x < 32.5 && o.y < 13.0 && o.z < 32.5 {
                (d.target, d.grudge) = (foe, 400);
            }
        }
    }

    // ---------------- 夜袭、打鸣 ----------------

    /// 夜里闻着味来的狼群和狐狸（夜里隔 80 刻，每个玩家看一次）。
    pub(super) fn raid(&mut self, v: &impl View, env: &Env) {
        if !env.seen || !self.world.spawn {
            return;
        }
        for (prey, hunter, odds) in [(Kind::Sheep, Kind::Wolf, 0.22), (Kind::Chicken, Kind::Fox, 0.25)] {
            let flock: Vec<DVec3> = self
                .list
                .iter()
                .filter(|m| {
                    let d = (m.pos - env.pos).abs();
                    m.kind == prey && m.alive() && m.trusted() && d.x < 32.5 && d.y < 13.0 && d.z < 32.5
                })
                .map(|m| m.pos)
                .collect();
            if flock.len() < 4 {
                continue;
            }
            let center = flock.iter().sum::<DVec3>() / flock.len() as f64;
            let cell = ((center.x.floor() as i32) >> 5, (center.z.floor() as i32) >> 5, hunter);
            if !self.raided.insert(cell) || self.f() >= odds {
                continue;
            }
            let about = |m: &Mob| m.kind == hunter && m.alive() && !m.has(flag::TAME) && (m.pos - center).abs().cmplt(DVec3::new(48.0, 12.0, 48.0)).all();
            if self.list.iter().any(about) {
                continue;
            }
            let n = if hunter == Kind::Wolf { 2 + self.n(3) } else { 1 };
            let mut howl = None;
            for k in 0..n {
                let Some(p) = self.lair(v, center, k as f32 * 3.0) else { continue };
                let cold = v.climate(p.x, p.z).cold(p.y);
                self.spawn(hunter, foot(p), false, cold);
                let m = self.list.last_mut().unwrap();
                (m.full, m.order) = (0, Some((center, 1.0)));
                howl.get_or_insert(m.pos);
            }
            if let Some(p) = howl.filter(|_| hunter == Kind::Wolf) {
                let pitch = 0.95 + self.f() * 0.1;
                self.out.cry(p, "entity.wolf.howl", 2.6, pitch);
            }
        }
    }

    fn lair(&mut self, v: &impl View, center: DVec3, turn: f32) -> Option<IVec3> {
        for _ in 0..12 {
            let a = (self.f() * std::f32::consts::TAU + turn) as f64;
            let d = 20.0 + self.f() as f64 * 12.0;
            let (x, z) = ((center.x + a.cos() * d).floor() as i32, (center.z + a.sin() * d).floor() as i32);
            if !v.loaded(x >> 4, z >> 4) {
                continue;
            }
            let p = IVec3::new(x, v.roof(x, z), z);
            let soil = matches!(reg().block(v.block(p - IVec3::Y)).name, "grass_block" | "snow_block" | "coarse_dirt" | "podzol");
            if soil && [p, p + IVec3::Y].iter().all(|q| reg().collision(v.block(*q)).is_empty() && reg().state(v.block(*q)).fluid == 0) && self.reach2(foot(p)) >= 256.0 {
                return Some(p);
            }
        }
        None
    }

    /// 天刚亮：最近的一两只鸡打鸣。
    pub(super) fn crow(&mut self, day: f64) {
        let now = self.tick;
        for p in self.crows.extract_if(.., |c| c.0 <= now).collect::<Vec<_>>() {
            let pitch = 0.95 + self.f() * 0.1;
            self.out.cry(p.1, "entity.chicken.crow", 1.5, pitch);
        }
        if day > 1000.0 {
            self.crowed = false;
            return;
        }
        if self.crowed || now % 20 != 0 {
            return;
        }
        let hens = self.list.iter().filter(|m| m.kind == Kind::Chicken && m.alive() && !m.baby()).map(|m| m.pos);
        let mut all: Vec<DVec3> = hens.chain(self.cages.iter().map(|p| p.as_dvec3() + 0.5)).filter(|p| self.reach2(*p) <= 2304.0).collect();
        if all.is_empty() {
            return;
        }
        all.sort_by(|a, b| self.reach2(*a).total_cmp(&self.reach2(*b)));
        self.crowed = true;
        self.crows.push((now, all[0]));
        if self.n(2) == 1
            && let Some(p) = all.get(1)
        {
            let late = self.between(30, 60) as u64;
            self.crows.push((now + late, *p));
        }
    }

    /// 放出笼子里的鸡、孵出来的小鸡：都认人。
    pub fn add_hen(&mut self, pos: DVec3, baby: bool, food: u8, health: f32) {
        self.spawn(Kind::Chicken, pos, baby, false);
        let m = self.list.last_mut().unwrap();
        m.trust();
        if !baby {
            (m.care.food, m.health) = (food, health.clamp(0.5, 4.0));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Nibble {
    None,
    Busy,
    Ate,
}

/// 羊往哪躲：背着 from，又往羊群中间靠。
fn steer(p: DVec3, from: DVec3, center: DVec3) -> Option<(DVec3, f32)> {
    let unit = |v: DVec3| v.with_y(0.0).normalize_or_zero();
    let d = unit(unit(p - from) * 0.85 + unit(center - p) * 0.65);
    (d != DVec3::ZERO).then(|| (p + d * 4.0, 1.3))
}

fn fodder(k: Kind) -> &'static str {
    match k {
        Kind::Pig => "pig",
        Kind::Chicken => "chicken",
        _ => "hay",
    }
}

fn eatable(id: BlockId, want: &str) -> bool {
    if id == AIR {
        return false;
    }
    want == "hay" && reg().block(id).name == "hay_block" || level::kind(id) == level::Kind::Trough && reg().is(id, "feed_type", want) && num(id, "level") > 0
}

/// 地上这东西有没有动物想捡。
pub fn wanted(name: &str) -> bool {
    name == "wheat" || SEEDS.contains(&name) || farm::rat_food(name)
}

/// 死了多给、少给的：(物品, 加减)。
pub(super) fn bonus(m: &Mob) -> &'static [(&'static str, i32)] {
    match (m.kind, m.robust(), m.thin()) {
        (Kind::Cow, true, _) => &[("beef", 2), ("leather", 1), ("bone", 1)],
        (Kind::Pig, true, _) => &[("porkchop", 2)],
        (Kind::Cow, _, true) => &[("beef", -1), ("leather", -1)],
        (Kind::Pig, _, true) => &[("porkchop", -1)],
        _ => &[],
    }
}
