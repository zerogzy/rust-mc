//! 动物：牛猪羊鸡怕生、要喂、会饿、会拉；夜里狼和狐狸来偷；牧羊；老鼠、麻雀、稻草人；牛肚子下的奶桶。
//! 数值用原模组的“超级琐事”档。
// 照抄 Farmers Dislikes（农夫琐事2）cn/eugene/farmersdislikes/{entity,event,mixin} 里的数值和规则
// 改动：
// - 原模组往原版的 Goal 里插；这里走引擎给动物留的口子 [`AnimalExt`]。
// - 饿、产奶、下蛋都是“还剩多少刻”的倒计时，动物想事情的时候顺手减。
// - 找饲料、找窝、找庄稼要看一大片方块，所有动物合起来一刻最多看一次（[`Farm::scan`]）。

mod bee;
mod dog;
mod night;
mod pail;
mod pest;
mod ranch;
mod spawn;

use crate::util::*;
use crate::{blocks, tips};
use modapi::{
    Act, AnimalExt, AttachKey, AttachmentType, BlockId, Cmd, DVec3, EntityKey, Herd, IVec3, Kind, Level, Mob, MobSnap, Moment, Registrar, Stack, Used, Watcher as Env, food, mob_flag as flag, reg,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// 牛猪羊最多多饱，鸡的在 [`crate::cage::FULL`]。
pub const FULL: u8 = 10;
/// 吃饱的狼、狐狸多久不再打猎。
const SATED: u16 = 18000;

/// 一只动物过日子的账。`serde(skip)` 的不进存档。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Care {
    /// 养熟了。
    pub trust: bool,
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
    /// 在牧羊的狗。
    pub herding: bool,
    /// 蜜蜂带着糖浆往回飞。
    pub syrup: bool,

    /// 正在忙的那一格，走了多久，已经吃、啄、翻了多久或还剩多久。
    #[serde(skip)]
    spot: Option<IVec3>,
    #[serde(skip)]
    way: u16,
    #[serde(skip)]
    chew: u16,
    /// 过多久再找下一回。
    #[serde(skip)]
    seek: u16,
    /// 看中了地上的哪件东西，过多久再看一遍地上。
    #[serde(skip)]
    bite: Option<DVec3>,
    #[serde(skip)]
    sniff: u16,
    /// 发火前的警告、下次吼叫。
    #[serde(skip)]
    warn: u8,
    #[serde(skip)]
    roar: u8,
    /// 牧羊犬干完活往回走；老鼠掀开了箱子盖。
    #[serde(skip)]
    back: bool,
    /// 鸡的窝；麻雀飞到半路以后落在哪。
    #[serde(skip)]
    perch: Option<DVec3>,
    /// 欺负过羊群，还记多久。
    #[serde(skip)]
    menace: u16,
    /// 稻草人上次挨打是哪一刻。
    #[serde(skip)]
    struck: u64,
}

impl Default for Care {
    fn default() -> Self {
        Self {
            trust: false,
            food: 0,
            body: 0,
            hunger: crate::cage::HUNGER as u16,
            starve: crate::cage::STARVE as u16,
            milk: 0,
            taken: 0,
            egg: 0,
            truffle: 0,
            herding: false,
            syrup: false,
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
            menace: 0,
            struck: 0,
        }
    }
}

static CARE: OnceLock<AttachKey<Care>> = OnceLock::new();
/// 老鼠、麻雀、稻草人、牛肚子下的奶桶。
static KINDS: OnceLock<[EntityKey; 4]> = OnceLock::new();
/// 吹牧羊哨的人：第几刻、在哪。
static WHISTLES: OnceLock<AttachKey<Vec<(u64, [f64; 3])>>> = OnceLock::new();

/// 改它的账。
pub fn care(m: &mut Mob) -> &mut Care {
    m.data_of(*CARE.get().expect("附件在启动时登记"))
}

/// 读它的账；客户端上是服务端发来的那几项。
pub fn seen(m: &Mob) -> Care {
    CARE.get().map(|&k| m.get_data(k)).unwrap_or_default()
}

fn own(k: usize) -> Kind {
    KINDS.get().map_or(Kind::Cow, |a| a[k].kind)
}

pub fn rat() -> Kind {
    own(0)
}

pub fn sparrow() -> Kind {
    own(1)
}

pub fn scarecrow() -> Kind {
    own(2)
}

pub fn pail() -> Kind {
    own(3)
}

/// 奶桶里有多少、踢翻了没有（画它用）。
pub fn pail_of(m: &Mob) -> Pail {
    pail::read(m)
}

pub use bee::{RATION, care_of, managed, placed as feeder_placed};
pub use pail::Pail;

/// 要照顾的农场动物。
pub fn farm(k: Kind) -> bool {
    [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken].contains(&k)
}

/// 最多多饱。
pub fn full(k: Kind) -> u8 {
    if k == Kind::Chicken { crate::cage::FULL as u8 } else { FULL }
}

/// 喂一口、饿一次各多少。
fn portion(k: Kind) -> u8 {
    if k == Kind::Chicken { 1 } else { 2 }
}

/// 养熟了的农场动物。
pub fn trusted(m: &Mob) -> bool {
    farm(m.kind) && seen(m).trust
}

/// 会饿的：养熟了的成年。
pub fn kept(m: &Mob) -> bool {
    !m.baby() && trusted(m)
}

pub fn robust(m: &Mob) -> bool {
    kept(m) && seen(m).body >= 3
}

pub fn thin(m: &Mob) -> bool {
    kept(m) && seen(m).body <= -3
}

/// 这一轮还能挤几份。
pub fn milk_left(m: &Mob) -> u8 {
    let c = seen(m);
    if kept(m) && c.food >= FULL && c.milk == 0 { pail::ROUND - c.taken.min(2) } else { 0 }
}

/// 养熟：喂饱，以后走远也留着。
pub fn trust(m: &mut Mob) {
    m.set(flag::KEEP, true);
    let food = full(m.kind);
    let c = care(m);
    (c.trust, c.food, c.hunger, c.starve) = (true, food, crate::cage::HUNGER as u16, crate::cage::STARVE as u16);
}

fn nourish(m: &mut Mob, n: u8) {
    if kept(m) {
        let full = full(m.kind);
        let c = care(m);
        (c.food, c.starve) = ((c.food + n).min(full), crate::cage::STARVE as u16);
    }
}

/// 一只养熟的鸡。
fn hen(baby: bool) -> Mob {
    let mut m = Mob::default();
    (m.kind, m.health, m.age, m.peck) = (Kind::Chicken, 4.0, if baby { -24000 } else { 0 }, 200);
    trust(&mut m);
    m
}

/// 孵出来的小鸡。
pub fn chick(pos: DVec3) -> Cmd {
    let mut m = hen(true);
    (m.pos, m.old) = (pos, pos);
    Cmd::AddMob { mob: MobSnap(std::sync::Arc::new(m)), pos }
}

/// 放出笼子里的鸡。
pub fn freed(pos: DVec3, food: u16, health: f32) -> Cmd {
    let mut m = hen(false);
    care(&mut m).food = food as u8;
    m.health = health.clamp(0.5, 4.0);
    (m.pos, m.old) = (pos, pos);
    Cmd::AddMob { mob: MobSnap(std::sync::Arc::new(m)), pos }
}

/// 老鼠吃的：能吃的东西，还有皮革、马鞍、书本纸张这些。
fn rat_food(name: &str) -> bool {
    food(name).is_some() && !name.contains("_bucket") && name != "farmers_dislikes:water_bottle"
        || matches!(name, "leather" | "rabbit_hide" | "saddle" | "item_frame" | "glow_item_frame" | "paper" | "book" | "writable_book" | "written_book")
}

fn is_seed(name: &str) -> bool {
    crate::feed::SEEDS.contains(&name)
}

/// 脚底中间。
fn foot(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

fn cell(m: &Mob) -> IVec3 {
    (m.pos + DVec3::Y * 0.1).floor().as_ivec3()
}

/// 一圈圈往外找第一个合适的格子。
fn nearest(c: IVec3, r: i32, y: std::ops::RangeInclusive<i32>, good: &dyn Fn(IVec3) -> bool) -> Option<IVec3> {
    for k in 0..=r {
        for dx in -k..=k {
            let step = if dx.abs() == k { 1 } else { (2 * k).max(1) };
            for dz in (-k..=k).step_by(step as usize) {
                if let Some(p) = y.clone().map(|dy| c + IVec3::new(dx, dy, dz)).find(|p| good(*p)) {
                    return Some(p);
                }
            }
        }
    }
    None
}

/// 站在 p 旁边（或者上面）的哪一格够得着它。
fn beside(h: &Herd, kind: Kind, from: DVec3, p: IVec3, top: bool) -> Option<IVec3> {
    let around = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::Y];
    let ok = around[..if top { 5 } else { 4 }].iter().map(|d| p + *d).filter(|q| h.stands(kind, *q));
    ok.min_by(|a, b| a.as_dvec3().distance_squared(from).total_cmp(&b.as_dvec3().distance_squared(from)))
}

/// 箱子、陷阱箱、木桶。
fn is_store(id: BlockId) -> bool {
    matches!(reg().block(id).name, "chest" | "trapped_chest" | "barrel")
}

/// 找地上的东西吃到哪一步了。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nibble {
    None,
    Busy,
    Ate,
}

/// 一局世界里大家共用的。
#[derive(Default)]
struct Farm {
    /// 上一次看一大片方块是第几刻。
    scanned: u64,
    ticks: u64,
    /// 地上动物会捡的。
    crumbs: Vec<(DVec3, &'static str)>,
    /// 附近的方块实体：(在哪, 有没有老鼠想吃的)，和分好类的：箱子、有吃的的箱子、装着鸡的笼子。
    boxes: Option<Vec<(IVec3, bool)>>,
    homes: Vec<IVec3>,
    stores: Vec<IVec3>,
    cages: Vec<IVec3>,
    scarers: Vec<DVec3>,
    /// 今夜来过的地方。
    raided: HashSet<(i32, i32, Kind)>,
    crowed: bool,
    crows: Vec<(u64, DVec3)>,
    /// 看到第几刻的牧羊哨。
    whistle: Option<u64>,
    whistles: Vec<DVec3>,
    bees: bee::Bees,
}

impl Farm {
    /// 要看一大片方块之前先问：这一刻还轮得到吗。
    fn scan(&mut self, h: &Herd) -> bool {
        self.scanned != h.tick_count() && {
            self.scanned = h.tick_count();
            true
        }
    }

    /// 看看地上有没有想吃的，走过去吃掉一个。
    #[allow(clippy::too_many_arguments)]
    fn nibble(&mut self, h: &mut Herd, m: &mut Mob, step: u16, good: &dyn Fn(&str) -> bool, every: (u32, u32), reach: f64, pace: f32) -> Nibble {
        let c = care(m);
        c.sniff = c.sniff.saturating_sub(step);
        if self.crumbs.is_empty() {
            c.bite = None;
            return Nibble::None;
        }
        let (bite, sniff) = (c.bite, c.sniff);
        let near = |list: &[(DVec3, &'static str)], c: DVec3, r: DVec3| {
            let close = list.iter().enumerate().filter(|(_, (p, n))| (*p - c).abs().cmple(r).all() && good(n));
            close.min_by(|a, b| a.1.0.distance_squared(c).total_cmp(&b.1.0.distance_squared(c))).map(|x| x.0)
        };
        let at = match bite {
            Some(p) => p,
            None if sniff > 0 => return Nibble::None,
            None => {
                care(m).sniff = h.between(every.0, every.1) as u16;
                let Some(i) = near(&self.crumbs, m.pos, DVec3::new(8.0, 3.0, 8.0)) else { return Nibble::None };
                let p = self.crumbs[i].0;
                let c = care(m);
                (c.bite, c.way) = (Some(p), 0);
                p
            }
        };
        // 东西可能被挪动、捡走了
        let Some(i) = near(&self.crumbs, at, DVec3::splat(1.0)) else {
            care(m).bite = None;
            return Nibble::None;
        };
        let (p, name) = self.crumbs[i];
        m.act = modapi::Act::Follow;
        care(m).way += step;
        if m.pos.distance_squared(p) <= reach.max(1.25) {
            h.eat_item(p, name);
            self.crumbs.swap_remove(i);
            h.stop(m);
            let c = care(m);
            (c.bite, c.way) = (None, 0);
            munch(h, m);
            return Nibble::Ate;
        }
        h.go(m, p, pace, true);
        let stuck = m.goal.is_none();
        let c = care(m);
        if stuck && c.way > 20 || c.way > 300 {
            (c.bite, c.sniff, c.way) = (None, 100, 0);
            return Nibble::None;
        }
        Nibble::Busy
    }
}

/// 嚼东西的声音。
fn munch(h: &mut Herd, m: &Mob) {
    let pitch = 0.9 + h.float() * 0.2;
    h.cry(m.pos, "entity.generic.eat", 0.8, pitch);
}

/// `p` 附近 `r` 格里的玩家头一次遇到这件事。
fn tip_near(h: &mut Herd, key: &'static str, p: DVec3, r: f64) {
    let near: Vec<u32> = h.players().iter().filter(|e| e.pos.distance_squared(p) <= r * r).map(|e| e.who).collect();
    for who in near {
        h.tell(who, tips::first(key));
    }
}

fn staff(env: &Env) -> bool {
    env.seen && [env.held, env.off].contains(&Some("farmers_dislikes:shepherd_staff"))
}

impl AnimalExt for Farm {
    fn survey(&mut self, lv: &Level, items: &[(DVec3, Stack)], players: &[Env]) {
        self.bees.survey(lv);
        if self.ticks % 10 == 0 {
            self.crumbs.clear();
            self.crumbs.extend(items.iter().map(|(p, s)| (*p, s.name())).filter(|(_, n)| *n == "wheat" || is_seed(n) || rat_food(n)));
        }
        if self.ticks % 100 == 0 {
            let close = lv.entities.iter().filter(|(p, _)| players.iter().any(|e| p.as_dvec3().distance_squared(e.pos) < 9216.0));
            self.boxes = Some(close.map(|(p, b)| (*p, b.items.iter().flatten().any(|s| rat_food(s.name())))).collect());
        }
        let Some(&k) = WHISTLES.get() else { return };
        let blown = lv.attachments.get(k).map_or(&[][..], |l| &l[..]);
        let last = blown.iter().map(|w| w.0).max();
        // 刚打开的世界里以前吹的不算
        let from = self.whistle.unwrap_or(lv.time.saturating_sub(1));
        self.whistles.extend(blown.iter().filter(|w| w.0 > from).map(|w| DVec3::from_array(w.1)));
        self.whistle = Some(last.map_or(from, |t| t.max(from)));
    }

    fn level_tick(&mut self, h: &mut Herd) {
        self.ticks += 1;
        self.bees.level_tick(h);
        if let Some(list) = self.boxes.take() {
            let is = |p: &IVec3| is_store(h.block(*p));
            self.homes = list.iter().map(|b| b.0).filter(is).collect();
            self.stores = list.iter().filter(|b| b.1).map(|b| b.0).filter(is).collect();
            self.cages = list.iter().map(|b| b.0).filter(|p| crate::util::is(h.block(*p), crate::cage::CAGE) && reg().is(h.block(*p), "occupied", "true")).collect();
        }
        for p in std::mem::take(&mut self.whistles) {
            let who = h.players().iter().min_by(|a, b| a.pos.distance_squared(p).total_cmp(&b.pos.distance_squared(p))).copied();
            if let Some(env) = who {
                dog::whistle(h, &env);
            }
        }
        self.infest(h);
        self.night(h);
        self.crow(h);
        for env in h.players().to_vec() {
            if staff(&env) && h.tick_count() % 10 == 0 {
                dog::tighten(h, &env);
            }
            if env.seen && !env.sneaking {
                trample(h, DVec3::new(env.pos.x, env.bbox.min.y, env.pos.z));
            }
        }
        if h.tick_count() % 20 == 0 {
            self.scarers = h.list().iter().filter(|m| m.kind == scarecrow() && m.alive()).map(|m| m.pos).collect();
        }
    }

    fn tick(&mut self, h: &mut Herd, m: &mut Mob) {
        if farm(m.kind) || [Kind::Wolf, Kind::Fox].contains(&m.kind) || [rat(), sparrow(), pail()].contains(&m.kind) {
            let c = care(m);
            c.menace = c.menace.saturating_sub(1);
        }
        if m.kind == sparrow() {
            m.peck = m.peck.saturating_sub(1);
            if !m.on_ground && !m.has(flag::FLY) && m.vel.y < 0.0 {
                m.vel.y *= 0.6;
            }
        }
        if m.kind == pail() {
            pail::tick(m);
        } else if m.on_ground && m.kind != Kind::Chicken {
            trample(h, m.pos);
        }
    }

    fn think(&mut self, at: Moment, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
        match at {
            Moment::Start if m.kind == scarecrow() || m.kind == pail() => true,
            Moment::Start if m.kind == rat() => {
                self.idle_cry(h, env, m, step);
                self.rat(h, env, m, step);
                true
            }
            Moment::Start if m.kind == sparrow() => {
                if !env.night() {
                    self.idle_cry(h, env, m, step);
                }
                self.sparrow(h, env, m, step);
                true
            }
            Moment::Start if farm(m.kind) => {
                self.needs(h, m, step);
                // 上一次想的时候躲着人
                if m.doing() == Act::Flee && m.scare == 0 && m.target == 0 && h.tick_count() % 20 < step as u64 && self.wary(env, m).is_some() {
                    tip_near(h, "farmers_dislikes.msg.first_wild_animal", m.pos, 16.0);
                }
                // 饿了的叫得勤
                if m.alive() && kept(m) && seen(m).food < if m.kind == Kind::Chicken { 2 } else { 4 } && env.flat2(m.pos) < 1024.0 && h.int(1000) < 4 * step as u32 {
                    h.ambient(m);
                }
                false
            }
            Moment::Start => false,
            Moment::Fight => {
                self.hunt(h, env, m, step);
                ranch::rage(h, env, m, step)
            }
            Moment::Herd if m.kind == Kind::Bee => self.bees.sip(h, env, m, step),
            Moment::Herd => m.kind == Kind::Wolf && dog::shepherd(h, env, m, step),
            Moment::Idle if farm(m.kind) => {
                if self.chores(h, m, step) {
                    h.gaze(env, m, step);
                    return true;
                }
                ranch::munch_grass(h, m, step)
            }
            Moment::Idle => m.kind == Kind::Fox && self.raid_eggs(h, m, step),
        }
    }

    /// 认生的这会儿躲多远；None = 不躲。
    fn wary(&mut self, env: &Env, m: &Mob) -> Option<f64> {
        if !farm(m.kind) || m.baby() || seen(m).trust || staff(env) || m.leash.is_some() {
            return None;
        }
        let food = [env.held, env.off].into_iter().flatten().any(|h| m.kind.spec().food.contains(&h));
        match (env.sneaking, food) {
            (true, true) => None,
            (true, false) => Some(3.0),
            _ => Some(12.0),
        }
    }

    fn interact(&mut self, h: &mut Herd, i: usize, held: Option<&'static str>, env: &Env) -> Option<Used> {
        let (kind, held) = (h.list()[i].kind, held.unwrap_or(""));
        if kind == pail() {
            return Some(pail::click(h, i, held, env));
        }
        if [rat(), sparrow(), scarecrow()].contains(&kind) {
            return Some(Used::Pass);
        }
        if farm(kind) { ranch::tend(h, i, held, env) } else { None }
    }

    fn born(&mut self, h: &mut Herd, m: &mut Mob, mate: usize, child: u32) {
        ranch::born(h, m, mate, child);
    }

    fn grazed(&mut self, _: &mut Herd, m: &mut Mob) -> bool {
        ranch::grazed(m)
    }

    fn bit(&mut self, h: &mut Herd, m: &mut Mob, i: usize) {
        dog::bit(h, m, i);
    }

    /// 打死了：吃饱了，好一阵不再打猎。
    fn killed(&mut self, m: &mut Mob) {
        if [Kind::Wolf, Kind::Fox, Kind::Cat].contains(&m.kind) {
            m.full = if m.kind == Kind::Cat { 0 } else { SATED };
            m.health = (m.health + 4.0).min(m.max_hp());
        }
    }

    fn hurt(&mut self, h: &mut Herd, i: usize, by: u32) {
        if h.list()[i].kind == Kind::Sheep && by != 0 && h.player(by).is_none() {
            let pos = h.list()[i].pos;
            dog::rally(h, pos, by);
        }
    }

    fn lay(&mut self, h: &mut Herd, m: &mut Mob) -> bool {
        m.kind == Kind::Chicken && {
            ranch::lay(h, m);
            true
        }
    }

    fn hive(&mut self, h: &mut Herd, p: IVec3, id: BlockId, bees: usize) -> bool {
        self.bees.hive(h, p, id, bees)
    }

    fn came_home(&mut self, _: &mut Herd, p: IVec3, m: &mut Mob) {
        self.bees.came_home(p, m);
    }

    fn flower(&self, p: IVec3) -> bool {
        self.bees.flower(p)
    }

    fn pollinated(&mut self, _: &mut Herd, p: IVec3) {
        self.bees.pollinated(p);
    }

    /// 扔出去的鸡蛋孵不出鸡，要在干草块上孵。
    fn hatches(&self, kind: Kind) -> bool {
        kind != Kind::Chicken
    }
}

/// 脚下踩着蛋：百分之一的机会踩碎。
fn trample(h: &mut Herd, foot: DVec3) {
    let p = (foot - DVec3::Y * 0.1).floor().as_ivec3();
    if is(h.block(p), blocks::EGG) && h.int(100) == 0 {
        h.edit(move |c| blocks::crush(c, p));
    }
}

pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) {
    // 客户端要看的：养熟没有、能不能挤奶、饱几分、体况、挤了几份
    let write = |c: &Care, out: &mut Vec<u8>| out.extend([c.trust as u8 | ((c.milk > 0) as u8) << 1, c.food, (c.body + 3) as u8, c.taken]);
    let read = |b: &[u8]| {
        let &[flags, food, body, taken] = b else { return None };
        Some(Care { trust: flags & 1 != 0, milk: (flags >> 1 & 1) as u16, food, body: body as i8 - 3, taken, ..Care::default() })
    };
    let _ = CARE.set(r.attachment("care", AttachmentType::builder(Care::default).serialize().sync(write, read).build()));
    let _ = WHISTLES.set(r.attachment("whistles", AttachmentType::builder(Vec::new).build()));
    pail::register(r);
    bee::register(r);
    let [rat, sparrow, crow] = pest::register(r, all);
    let _ = KINDS.set([rat, sparrow, crow, pail::entity(r)]);
    crate::client::register(r, [("rat", rat), ("sparrow", sparrow), ("scarecrow", crow)]);
    spawn::register(r, sparrow);
    dog::register(r, all);
    ranch::register(r);
    r.animal_ext(|| Box::new(Farm::default()));
}
