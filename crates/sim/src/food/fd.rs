//! 农夫乐事：作物（番茄、水稻、卷心菜、洋葱）、沃土和有机肥、蘑菇群落、野生作物、绳子、安全网、宴席、派、
//! 炉灶、厨锅、平底锅、砧板、篮子、橱柜。照 Farmer's Delight 的各方块类和方块实体写。
//!
//! 和原模组不一样的地方（结果一样）：厨锅拆掉时锅里盛好的饭跟其他东西一起掉出来（原模组存在锅这件物品上）。

use super::{btag, knife, matches, recipes};
use crate::item::{Slot, Stack};
use crate::level::{Kind, kind};
use crate::place::*;
use crate::rules::rules;
use crate::uses::{Did, Hand, Menu};
use glam::{DVec3, IVec3};
use world::blocks::{DIR_NAMES, Support, flag, opposite, reg};
use world::{AIR, BlockId};

fn set_num(id: BlockId, p: &str, v: u32) -> BlockId {
    with(id, p, &v.to_string())
}

/// 耕地干了 / 被压坏以后变回什么。
pub fn soil(farmland: BlockId) -> BlockId {
    if named(farmland, "rich_soil_farmland") { base("rich_soil") } else { world::DIRT }
}

/// HeatableBlockEntity.isHeated：正下方是热源（有 lit 的要点着），或者隔一格导热的。
fn heat(id: BlockId) -> bool {
    btag(id, "farmersdelight:heat_sources") && (!reg().block(id).has("lit") || on(id, "lit"))
}

impl Edits<'_> {
    fn sky(&self, p: IVec3) -> bool {
        self.world.light(p)[0] >= 15
    }

    pub fn heated(&self, p: IVec3, direct: bool) -> bool {
        let below = self.get(p + vec(DOWN));
        heat(below) || !direct && btag(below, "farmersdelight:heat_conductors") && heat(self.get(p + vec(DOWN) * 2))
    }

    fn held_name(h: &Hand) -> &'static str {
        h.held.map_or("", |s| s.name())
    }

    // ---------------- 站不站得住 ----------------

    /// 农夫乐事方块的 canSurvive；`c` = 类链里正看到的那一节。None = 不归这里管。
    pub(crate) fn fd_survives(&self, c: &str, id: BlockId, p: IVec3) -> Option<bool> {
        let under = self.get(p + vec(DOWN));
        let light = self.raw_light(p);
        let dirt = |q: BlockId| tag(q, "substrate_overworld") || kind(q) == Kind::Farmland;
        Some(match c {
            "FdBuddingBushBlock" => kind(under) == Kind::Farmland && light >= 8,
            "FdTomatoBlock" => {
                if matches!(reg().block(under).name, "tomatoes" | "tomatoes_on_rope") {
                    light >= 8 || self.sky(p)
                } else {
                    tag(under, "supports_crops") && (light >= 8 || self.sky(p))
                }
            }
            "FdRiceBlock" => dirt(under),
            "FdRicePaniclesBlock" => (light >= 8 || self.sky(p)) && named(under, "rice"),
            "FdMushroomColonyBlock" => tag(under, "overrides_mushroom_light_requirement") || light < 13 && reg().state(under).flag(flag::SOLID_RENDER),
            "FdWildCropBlock" => dirt(under) || tag(under, "sand"),
            "FdSandyShrubBlock" => tag(under, "sand"),
            "FdWildRiceBlock" => {
                if reg().is(id, "half", "upper") {
                    named(under, "wild_rice") && reg().is(under, "half", "lower")
                } else {
                    (dirt(under) || tag(under, "sand")) && self.water_at(p) && reg().state(self.get(p)).fluid_amount() == 8
                }
            }
            // 玉米（mmlib HighCropBlock）：上半截要下面是没长上半截的、够 4 龄的玉米
            "CdHighCropBlock" => {
                if kind(under) == Kind::CdCorn {
                    !on(under, "upper") && (light >= 8 || self.sky(p)) && num(under, "age") >= CORN_UPPER_AGE
                } else {
                    kind(under) == Kind::Farmland && (light >= 8 || self.sky(p))
                }
            }
            "FdFeastBlock" | "FdPieBlock" => self.sturdy(p + vec(DOWN), UP, Support::Rigid),
            "FdCuttingBoardBlock" => self.sturdy(p + vec(DOWN), UP, Support::Rigid) || self.center(p + vec(DOWN), UP),
            // GrapeCropBlock.canSurvive：上面得是长满的葡萄藤架
            "KtGrapeCropBlock" => {
                let up = self.get(p + vec(UP));
                kind(up) == Kind::KtVineTrellis && num(up, "age") >= 3
            }
            _ => return self.kc_survives(c, id, p),
        })
    }

    // ---------------- 放下 ----------------

    /// 农夫乐事方块的 getStateForPlacement。None = 不归这里管；Some(None) = 放不下。
    pub(crate) fn fd_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        let here = self.get(p);
        let source = reg().state(here).water() && reg().state(here).fluid_amount() == 8;
        let front = c.facing();
        Some(match kind(id) {
            Kind::FdRice => source.then_some(id),
            Kind::FdWildRice => (source && p.y + 1 < world::WORLD_HEIGHT && self.get(p + vec(UP)) == AIR).then_some(withb(id, "waterlogged", true)),
            Kind::FdRope => Some(self.rope_state(withb(id, "waterlogged", source), p, horizontal(c.u.face))),
            Kind::FdPot => {
                let s = face(id, opposite(front));
                Some(if c.u.face == DOWN { with(s, "support", "handle") } else { with(s, "support", self.tray(p)) })
            }
            Kind::FdSkillet => Some(withb(face(id, front), "support", self.tray(p) == "tray")),
            Kind::FdPie => Some(face(id, front)),
            Kind::FdBasket => Some(face(id, opposite(c.looking()[0]))),
            Kind::FdStove => Some(withb(face(id, opposite(front)), "lit", true)),
            _ if is(id, "FdRopeFenceBlock") => Some(HORIZONTAL.iter().fold(id, |s, &d| withb(s, DIR_NAMES[d], self.rope_fence_connects(p, d)))),
            _ => return self.kc_placement(id, c),
        })
    }

    /// 锅、平底锅底下是营火 / 火 / 岩浆：架子放下来。
    fn tray(&self, p: IVec3) -> &'static str {
        if btag(self.get(p + vec(DOWN)), "farmersdelight:tray_heat_sources") { "tray" } else { "none" }
    }

    /// RopeBlock.getStateWithConnections：横着放能拴在实心面上，竖着放只连绳子和墙。
    pub(crate) fn rope_state(&self, id: BlockId, p: IVec3, sideways: bool) -> BlockId {
        let ties = |n: BlockId| is(n, "IronBarsBlock") || tag(n, "walls");
        let s = withb(id, "tied_to_bell", named(self.get(p + vec(UP)), "bell"));
        HORIZONTAL.iter().fold(s, |s, &d| {
            let q = p + vec(d);
            let n = self.get(q);
            let v = if sideways { !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || ties(n) } else { ties(n) };
            withb(s, DIR_NAMES[d], v)
        })
    }

    fn rope_fence_connects(&self, p: IVec3, d: usize) -> bool {
        let n = self.get(p + vec(d));
        !no_connect(n) && reg().state(n).sturdy(opposite(d), Support::Full) || named(n, "rope_fence") || named(n, "rope_fence_gate") && gate_connects(n, opposite(d))
    }

    // ---------------- 邻居变了 ----------------

    pub(crate) fn fd_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            Kind::FdRice => {
                if !self.survives(id, p) {
                    AIR
                } else if d == UP {
                    withb(id, "supporting", named(n, "rice_panicles"))
                } else {
                    id
                }
            }
            Kind::FdRope => {
                let bell = if d == UP { named(n, "bell") } else { on(id, "tied_to_bell") };
                let s = withb(id, "tied_to_bell", bell);
                if horizontal(d) { withb(s, DIR_NAMES[d], is(n, "IronBarsBlock") || tag(n, "walls")) } else { s }
            }
            Kind::FdPot if !horizontal(d) && !reg().is(id, "support", "handle") => with(id, "support", self.tray(p)),
            Kind::FdSkillet if !horizontal(d) => withb(id, "support", self.tray(p) == "tray"),
            _ if is(id, "FdRopeFenceBlock") && horizontal(d) => withb(id, DIR_NAMES[d], self.rope_fence_connects(p, d)),
            _ => return self.kc_shape(id, p, d, n),
        })
    }

    // ---------------- 随机刻 ----------------

    /// 农夫乐事方块的 randomTick；不归这里管返回 false。
    pub(crate) fn fd_random_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        let up = p + vec(UP);
        match kind(id) {
            Kind::CdCorn => {
                if self.raw_light(p) >= 9 {
                    let f = self.growth_speed(p, id);
                    let n = (25.0 / f) as i32 + 1;
                    let age = num(id, "age");
                    if age < 7 && self.int(n) == 0 {
                        self.set(p, set_num(id, "age", age + 1));
                    }
                    if !on(id, "upper") && age >= CORN_UPPER_AGE && self.int(n) == 0 && self.get(up) == AIR {
                        let top = withb(reg().block(id).base, "upper", true);
                        if self.survives(top, up) {
                            self.set(up, top);
                        }
                    }
                }
            }
            Kind::FdBudding => {
                if self.raw_light(p) >= 9 {
                    let age = num(id, "age");
                    let n = (25.0 / self.growth_speed(p, id)) as i32 + 1;
                    if age <= 3 && self.int(n) == 0 {
                        self.set(p, if age >= 3 { base("tomatoes") } else { set_num(id, "age", age + 1) });
                    }
                }
            }
            Kind::FdTomato => {
                if named(id, "tomatoes") && on(id, "ropelogged") {
                    self.set(p, set_num(base("tomatoes_on_rope"), "age", num(id, "age")));
                    return true;
                }
                if self.raw_light(p) >= 9 {
                    let age = num(id, "age");
                    // 番茄长得快：speed 固定 5
                    if age < 3 && self.int(6) == 0 {
                        self.set(p, set_num(id, "age", age + 1));
                    }
                    self.climb_rope(p);
                }
            }
            Kind::FdRice => {
                if self.raw_light(up) >= 6 {
                    let age = num(id, "age");
                    if age <= 3 && self.int(3) == 0 {
                        if age == 3 {
                            let top = base("rice_panicles");
                            if self.get(up) == AIR && self.survives(top, up) {
                                self.set(up, top);
                            }
                        } else {
                            self.set(p, set_num(id, "age", age + 1));
                        }
                    }
                }
            }
            Kind::FdColony => {
                let age = num(id, "age");
                if age < 3 && btag(self.get(p + vec(DOWN)), "farmersdelight:mushroom_colony_growable_on") && self.int(4) == 0 {
                    self.set(p, set_num(id, "age", age + 1));
                }
            }
            Kind::FdRichSoil => {
                let a = self.get(up);
                let colony = match reg().block(a).name {
                    "brown_mushroom" => Some("brown_mushroom_colony"),
                    "red_mushroom" => Some("red_mushroom_colony"),
                    _ => None,
                };
                match colony {
                    Some(c) => self.set(up, base(c)),
                    None => self.rich_boost(p),
                }
            }
            Kind::FdCompost => {
                let mut chance = 0.0f32;
                let mut wet = false;
                let mut sky = 0;
                for x in -1..=1 {
                    for y in -1..=1 {
                        for z in -1..=1 {
                            let q = p + IVec3::new(x, y, z);
                            let n = self.get(q);
                            if btag(n, "farmersdelight:compost_activators") {
                                chance += 0.02;
                            }
                            wet |= self.water_at(q);
                            sky = sky.max(self.world.light(q + vec(UP))[0]);
                        }
                    }
                }
                chance += if sky > 12 { 0.1 } else { 0.05 };
                chance += if wet { 0.1 } else { 0.0 };
                if self.float() <= chance {
                    let c = num(id, "composting");
                    self.set(p, if c == 7 { base("rich_soil") } else { set_num(id, "composting", c + 1) });
                }
            }
            Kind::Farmland if named(id, "rich_soil_farmland") => {
                // RichSoilFarmlandBlock.randomTick：不会干成土；湿透了还能催旁边的作物
                let wet = (-4..=4).any(|x| (-4..=4).any(|z| (0..=1).any(|y| self.water_at(p + IVec3::new(x, y, z))))) || self.raining_at(up);
                let m = num(id, "moisture");
                if !wet {
                    if m > 0 {
                        self.set(p, set_num(id, "moisture", m - 1));
                    }
                } else if m < 7 {
                    self.set(p, with(id, "moisture", "7"));
                } else {
                    self.rich_boost(p);
                }
            }
            _ => return self.kc_random_tick(p, id),
        }
        true
    }

    /// RichSoilBlock.tryBoostingPlantsAboveAndBelow：两成机会给上面（或者挂在下面的洞穴藤）用一次骨粉。
    fn rich_boost(&mut self, p: IVec3) {
        if self.float() > 0.2 {
            return;
        }
        let a = p + vec(UP);
        if !btag(self.get(a), "farmersdelight:planted_from_below") && self.boost_plant(a) {
            return;
        }
        let b = p + vec(DOWN);
        if btag(self.get(b), "farmersdelight:planted_from_below") {
            self.boost_plant(b);
        }
    }

    fn boost_plant(&mut self, q: IVec3) -> bool {
        let id = self.get(q);
        if id == AIR || btag(id, "farmersdelight:unaffected_by_rich_soil") || !self.bone_meal_on(q) {
            return false;
        }
        self.lv.puff("happy", q.as_dvec3() + DVec3::splat(0.5), DVec3::splat(0.4), 6);
        true
    }

    /// TomatoBlock.climbRopeAbove：上面是绳子、下面番茄不到三格高就爬上去。
    fn climb_rope(&mut self, p: IVec3) {
        let up = p + vec(UP);
        if !btag(self.get(up), "farmersdelight:ropes") {
            return;
        }
        let me = self.get(p);
        let mut h = 1;
        while reg().same_block(self.get(p - IVec3::Y * h), me) {
            h += 1;
        }
        if h < 3 {
            self.set(up, base("tomatoes_on_rope"));
        }
    }

    // ---------------- 骨粉 ----------------

    /// 农夫乐事方块的骨粉。None = 不归这里管；Some(用掉了没有)。
    pub(crate) fn fd_bone_meal(&mut self, p: IVec3, id: BlockId) -> Option<bool> {
        let up = p + vec(UP);
        Some(match kind(id) {
            Kind::CdCorn => self.corn_meal(p, id),
            Kind::FdBudding => {
                let age = (num(id, "age") + 1 + self.int(4) as u32).min(7);
                if age <= 3 {
                    self.set(p, set_num(id, "age", age));
                } else {
                    self.set(p, set_num(base("tomatoes"), "age", age - 4));
                }
                true
            }
            Kind::FdTomato => {
                if !self.tomato_valid(p, id) {
                    return Some(false);
                }
                self.tomato_meal(p, id);
                true
            }
            Kind::FdRice => {
                let top = self.get(up);
                if named(top, "rice_panicles") && num(top, "age") >= 3 {
                    return Some(false);
                }
                let age = (num(id, "age") + 1 + self.int(4) as u32).min(7);
                if age <= 3 {
                    self.set(p, set_num(id, "age", age));
                } else if named(top, "rice_panicles") {
                    let n = (2 + self.int(4)) as u32 / 3;
                    self.set(up, set_num(top, "age", (num(top, "age") + n).min(3)));
                } else {
                    let panicles = base("rice_panicles");
                    if top == AIR && self.survives(panicles, up) {
                        self.set(p, set_num(id, "age", 3));
                        self.set(up, set_num(panicles, "age", age - 4));
                    }
                }
                true
            }
            Kind::FdColony => {
                let age = num(id, "age");
                if age >= 3 {
                    return Some(false);
                }
                let n = 1 + self.int(2) as u32;
                self.set(p, set_num(id, "age", (age + n).min(3)));
                true
            }
            Kind::FdWild => {
                if self.float() < 0.8 {
                    self.spread_wild(p, id);
                }
                true
            }
            Kind::FdWildRice => {
                if self.float() < 0.3 {
                    if let Some(s) = Stack::named("wild_rice", 1) {
                        self.pop(p, s);
                    }
                }
                true
            }
            Kind::FdShrub => {
                // 沙地灌木丛的随机一片（patch：在周围试几次）
                for _ in 0..32 {
                    let q = up + IVec3::new(self.int(7) - self.int(7), self.int(3) - self.int(3), self.int(7) - self.int(7));
                    if self.get(q) == AIR && self.survives(id, q) {
                        self.set(q, reg().block(id).base);
                    }
                }
                true
            }
            _ => return self.kc_bone_meal(p, id),
        })
    }

    fn tomato_valid(&self, p: IVec3, id: BlockId) -> bool {
        if num(id, "age") < 3 {
            return true;
        }
        let mut q = p;
        for _ in 0..2 {
            q += vec(UP);
            let n = self.get(q);
            if btag(n, "farmersdelight:ropes") {
                return true;
            }
            if !named(n, "tomatoes_on_rope") {
                return false;
            }
            if num(n, "age") < 3 {
                return true;
            }
        }
        false
    }

    /// TomatoBlock.performBonemeal。
    fn tomato_meal(&mut self, p: IVec3, id: BlockId) {
        if named(id, "tomatoes") && on(id, "ropelogged") {
            self.set(p, set_num(base("tomatoes_on_rope"), "age", num(id, "age")));
            return;
        }
        let age = num(id, "age") + (2 + self.int(4)) as u32 / 2;
        if age <= 3 {
            self.set(p, set_num(id, "age", age));
            if self.float() < 0.3 {
                self.climb_rope(p);
            }
        } else {
            let up = p + vec(UP);
            let a = self.get(up);
            if btag(a, "farmersdelight:ropes") {
                self.climb_rope(p);
            } else if named(a, "tomatoes_on_rope") && self.tomato_valid(up, a) {
                self.tomato_meal(up, a);
            }
        }
    }

    /// WildCropBlock.performBonemeal：周围 9×3×9 里同种不到 10 株就在旁边再长一株。
    fn spread_wild(&mut self, p: IVec3, id: BlockId) {
        let mut limit = 10;
        for x in -4..=4 {
            for y in -1..=1 {
                for z in -4..=4 {
                    if reg().same_block(self.get(p + IVec3::new(x, y, z)), id) {
                        limit -= 1;
                        if limit <= 0 {
                            return;
                        }
                    }
                }
            }
        }
        let mut at = p;
        let r = |e: &mut Self| IVec3::new(e.int(3) - 1, e.int(2) - e.int(2), e.int(3) - 1);
        let mut q = at + r(self);
        for _ in 0..4 {
            if self.get(q) == AIR && self.survives(id, q) {
                at = q;
            }
            q = at + r(self);
        }
        if self.get(q) == AIR && self.survives(id, q) {
            self.set(q, id);
        }
    }

    // ---------------- 右键 ----------------

    /// 右键农夫乐事的方块。
    pub(crate) fn use_fd(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let held = Self::held_name(h);
        let empty = h.held.is_none();
        match kind(id) {
            Kind::FdTomato => {
                if num(id, "age") < 3 {
                    return Did::Pass;
                }
                let n = 1 + self.int(2) as u8;
                if let Some(s) = Stack::named("tomato", n) {
                    self.pop(p, s);
                }
                if self.float() < 0.05
                    && let Some(s) = Stack::named("rotten_tomato", 1)
                {
                    self.pop(p, s);
                }
                let pitch = 0.8 + self.float() * 0.4;
                self.food_sound(p, "fd.block.tomatoes.pick_tomatoes", 1.0, pitch);
                self.set(p, with(id, "age", "0"));
                Did::Done
            }
            Kind::FdColony => {
                let age = num(id, "age");
                if age == 0 {
                    return Did::Pass;
                }
                let mushroom = if reg().block(id).name.starts_with("brown") { "brown_mushroom" } else { "red_mushroom" };
                if held == "shears" {
                    self.set(p, set_num(id, "age", age - 1));
                    self.lv.sound(p, "entity.sheep.shear", 1.0, 1.0);
                    if let Some(s) = Stack::named(mushroom, 1) {
                        self.pop(p, s);
                    }
                } else if knife(*h.held) {
                    self.set(p, with(id, "age", "0"));
                    let b = reg().block(id);
                    self.lv.sound(p, b.sounds[0].to_string(), 1.0, 1.0);
                    if let Some(s) = Stack::named(mushroom, age as u8) {
                        self.pop(p, s);
                    }
                } else {
                    return Did::Pass;
                }
                h.wear();
                Did::Done
            }
            Kind::FdRope => {
                if !empty {
                    return Did::Pass;
                }
                if u.shift {
                    // 收绳：从这根往下找到最底下那截拿走
                    let mut q = p + vec(DOWN);
                    while q.y >= 0 && kind(self.get(q)) == Kind::FdRope {
                        q += vec(DOWN);
                    }
                    q += vec(UP);
                    if !h.creative
                        && let Some(s) = Stack::named("rope", 1)
                    {
                        h.give.push(s);
                    }
                    let b = self.get(q);
                    self.lv.events.push(crate::level::Event::Broke { pos: q, id: b });
                    let left = self.leftover(b);
                    self.set(q, left);
                    return Did::Done;
                }
                // 拉绳子敲上面的钟
                let mut q = p + vec(UP);
                for _ in 0..24 {
                    let a = self.get(q);
                    if named(a, "bell") {
                        let f = cw(facing_of(a));
                        self.lv.sound(q, "block.bell.use", 2.0, 1.0);
                        self.lv.events.push(crate::level::Event::Ring { pos: q, dir: f });
                        return Did::Done;
                    } else if kind(a) == Kind::FdRope {
                        q += vec(UP);
                    } else {
                        return Did::Pass;
                    }
                }
                Did::Pass
            }
            Kind::FdFeast => self.take_serving(p, id, h),
            Kind::FdPie => {
                if knife(*h.held) {
                    self.bite_pie(p, id);
                    let slice = pie_slice(id);
                    let f = vec(opposite(from_yaw(u.yaw))).as_dvec3();
                    if let Some(s) = Stack::named(slice, 1) {
                        self.lv.events.push(crate::level::Event::Throw { pos: p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5), vel: DVec3::new(f.x * 0.15, 0.05, f.z * 0.15), stack: s });
                    }
                    self.food_sound(p, "fd.block.food.slice", 0.8, 0.8);
                    return Did::Done;
                }
                if !h.hungry {
                    return Did::Pass;
                }
                let Some(f) = crate::vitals::food(pie_slice(id)) else { return Did::Pass };
                // PieBlock.consumeBite：吃一角派的营养和效果（不打嗝，碎屑 bite_pie 放）
                h.ate = Some(f);
                self.bite_pie(p, id);
                self.lv.sound(p, "entity.generic.eat", 0.8, 0.8);
                Did::Done
            }
            Kind::FdStove => {
                let lit = on(id, "lit");
                if lit && held.ends_with("_shovel") {
                    self.lv.sound(p, "block.fire.extinguish", 0.5, 2.6);
                    self.set(p, withb(id, "lit", false));
                    h.wear();
                    return Did::Done;
                }
                if lit && held == "water_bucket" {
                    self.lv.sound(p, "entity.generic.extinguish_fire", 1.0, 1.0);
                    self.set(p, withb(id, "lit", false));
                    if !h.creative {
                        *h.held = Stack::named("bucket", 1);
                    }
                    return Did::Done;
                }
                if !lit && (held == "flint_and_steel" || held == "fire_charge") {
                    if held == "flint_and_steel" {
                        let pitch = self.float() * 0.4 + 0.8;
                        self.lv.sound(p, "item.flintandsteel.use", 1.0, pitch);
                        h.wear();
                    } else {
                        let pitch = (self.float() - self.float()) * 0.2 + 1.0;
                        self.lv.sound(p, "item.firecharge.use", 1.0, pitch);
                        h.spend();
                    }
                    self.set(p, withb(id, "lit", true));
                    return Did::Done;
                }
                // 放上去烤（营火的配方），一格一个
                let Some(s) = *h.held else { return Did::Pass };
                let Some((_, time)) = rules().campfire(s.id) else { return Did::Pass };
                if self.stove_covered(p) {
                    return Did::Pass;
                }
                let be = self.entity(p);
                let Some(i) = be.items.iter().position(|x| x.is_none()) else { return Did::Done };
                be.items[i] = Some(s.with(1).unwrap());
                let h2 = be.home();
                h2.cooks.resize(6, [0, 0]);
                h2.cooks[i] = [0, time];
                h.spend();
                self.lv.sound(p, "block.lantern.place", 0.5, 1.0);
                Did::Done
            }
            Kind::FdPot => {
                if empty && u.shift {
                    let s = if reg().is(id, "support", "handle") { with(id, "support", self.tray(p)) } else { with(id, "support", "handle") };
                    self.set(p, s);
                    self.lv.sound(p, "block.lantern.place", 0.7, 1.0);
                    return Did::Done;
                }
                // 拿着碗之类的直接盛一份
                if let Some(s) = *h.held {
                    let be = self.entity(p);
                    let vessel = be.home.as_ref().map_or("", |x| x.vessel.as_str());
                    if be.items[6].is_some() && !vessel.is_empty() && s.name() == vessel {
                        let meal = be.items[6].unwrap();
                        be.items[6] = meal.with(meal.count - 1);
                        h.spend();
                        h.give.push(meal.with(1).unwrap());
                        self.food_sound(p, "fd.block.food.take_portion", 1.0, 1.0);
                        return Did::Done;
                    }
                }
                Did::Open(Menu::Device(p))
            }
            Kind::FdSkillet => {
                let be = self.entity(p);
                match *h.held {
                    None => {
                        if let Some(s) = be.items[0].take() {
                            if h.creative {
                                return Did::Done;
                            }
                            *h.held = Some(s);
                        }
                        Did::Done
                    }
                    Some(s) => {
                        let Some((_, time)) = rules().campfire(s.id) else { return Did::Pass };
                        if be.items[0].is_some() || on(id, "waterlogged") {
                            return Did::Pass;
                        }
                        be.items[0] = Some(s);
                        let home = be.home();
                        home.need = skillet_time(time);
                        home.time = 0;
                        if !h.creative {
                            *h.held = None;
                        }
                        if self.heated(p, false) {
                            self.food_sound(p, "fd.block.skillet.add_food", 0.8, 1.0);
                        }
                        self.lv.sound(p, "block.lantern.place", 0.7, 1.0);
                        Did::Done
                    }
                }
            }
            Kind::FdBoard => self.use_cutting_board(p, id, u, h),
            Kind::FdBasket | Kind::FdCabinet => Did::Open(Menu::Chest(p, None)),
            Kind::KcPot => self.use_kc_pot(p, id, h),
            Kind::KcStove => self.use_kc_stove(p, id, h),
            Kind::KcOilPot => self.use_kc_oil_pot(p, id, h),
            Kind::KcBasin => self.use_kc_basin(p, id, h),
            Kind::KcStockpot => self.use_kc_stockpot(p, id, h),
            Kind::KcSteamer => self.use_kc_steamer(p, id, h),
            Kind::KcMill => self.use_kc_mill(p, id, h),
            Kind::KcBoard => self.use_kc_board(p, id, u, h),
            Kind::KcTray => self.use_kc_tray(p, id, u, h),
            Kind::KcFruit => self.use_kc_fruit(p, u, h),
            Kind::KcRacks => self.use_kc_racks(p, id, u, h),
            Kind::KcSpit => self.use_kc_spit(p, id, u, h),
            Kind::KcTeapot => self.use_kc_teapot(p, u, h),
            Kind::KcTrash => self.use_kc_trash(p, h),
            Kind::KcBanner => self.use_kc_banner(p, h),
            Kind::KcRecipe => self.use_kc_recipe(p, h),
            Kind::KgGrill => self.use_kg_grill(p, id, h),
            Kind::KgBottle => self.use_kg_bottle(p, id, h),
            Kind::KgPress => self.use_kg_press(p, id, h),
            Kind::KgVat => self.use_kg_vat(p, h),
            Kind::KgPlate => self.use_kg_plate(p, h),
            Kind::KtDrink | Kind::KtBottle | Kind::KtGlass | Kind::KtSignature => self.use_kt_bottle(p, id, h),
            Kind::KtShaker => self.use_kt_shaker(p, id, h),
            Kind::KtBarrel => self.use_kt_barrel(p, id, h),
            Kind::KtTub => self.use_kt_tub(p, h),
            Kind::KtTap => self.use_kt_tap(p, id, h),
            Kind::BcHook | Kind::BcBlock => self.use_bc_station(p, id, h),
            Kind::BcGrinder => self.use_bc_grinder(p, id, h),
            Kind::KtTrellis | Kind::KtVineTrellis | Kind::KtGrape | Kind::KtWildVine => self.use_kt_plant(p, id, h),
            Kind::KtHolder | Kind::KtTilted | Kind::KtCircular | Kind::KtCellar => self.use_kt_storage(p, id, u, h),
            Kind::KtBarCab => self.use_kt_bar_cabinet(p, id, u, h),
            Kind::KtGlassHolder => self.use_kt_glass_holder(p, u, h),
            Kind::KtSofa | Kind::KtStool | Kind::KtChalk | Kind::KtSandwich | Kind::KtLights | Kind::KtIncense => self.use_kt_deco(p, id, &u, h),
            Kind::KgRecipe => self.use_kg_recipe(p, h),
            // AdvancedRackBlock.useItemOn / useWithoutItem：拿什么都是打开设置界面
            Kind::KgRack => Did::Open(crate::uses::Menu::Device(p)),
            Kind::KcRistra | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTable | Kind::KcPlate | Kind::KcStack | Kind::KcCup | Kind::KcTeacup | Kind::KcMilkTea => self.use_kc_deco(p, id, u, h),
            Kind::KcBite | Kind::KcBite2 | Kind::KcBite9 => self.eat_kc_bite(p, id, h),
            _ => Did::Pass,
        }
    }

    fn bite_pie(&mut self, p: IVec3, id: BlockId) {
        let b = num(id, "bites");
        if b < 3 {
            self.set(p, set_num(id, "bites", b + 1));
        } else {
            self.set(p, AIR);
        }
        self.lv.events.push(crate::level::Event::Bits { id: reg().item_id(id).unwrap_or(id), pos: p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5), count: 3 });
    }

    /// FeastBlock.takeServing：拿着碗（份装食物的容器）盛一份；盛完了再点一下收掉盘子。
    fn take_serving(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let n = num(id, "servings");
        // 玉米乐事 PopcornBoxBlock.takeServing：空手抓，抓完给一张纸、盒子没了
        if named(id, "popcorn_box") {
            if n == 0 {
                self.lv.sound(p, "block.wool.break", 0.8, 0.8);
                self.destroy(p, id, None, true);
                return Did::Done;
            }
            if h.held.is_some() {
                return Did::Pass;
            }
            h.give.extend(Stack::named("caramel_popcorn", 1));
            if n == 1 {
                h.give.extend(Stack::named("paper", 1));
                self.set(p, AIR);
            } else {
                self.set(p, set_num(id, "servings", n - 1));
            }
            self.lv.sound(p, "item.armor.equip_generic", 1.0, 1.0);
            return Did::Done;
        }
        if n == 0 {
            self.lv.sound(p, "block.wood.break", 0.8, 0.8);
            let left = self.leftover(id);
            for s in self.drops(p, id, None) {
                self.pop(p, s);
            }
            self.set(p, left);
            return Did::Done;
        }
        let serving = feast_serving(id, n);
        let Some(item) = reg().item(serving) else { return Did::Pass };
        let want = rules().remainder(item);
        if h.held.is_none_or(|s| want.is_none_or(|w| w.id != s.id)) {
            return Did::Pass;
        }
        h.spend();
        h.give.push(Stack::new(item, 1));
        let s = set_num(id, "servings", n - 1);
        // 烤南瓜吃完没有剩的
        if n == 1 && named(id, "stuffed_pumpkin_block") {
            self.destroy(p, s, None, true);
        } else {
            self.set(p, s);
        }
        self.food_sound(p, "fd.block.food.take_portion", 1.0, 1.0);
        Did::Done
    }

    fn stove_covered(&self, p: IVec3) -> bool {
        // 炉灶上面的东西挡住烤的那块（3..13 × 0..1）
        let above = self.get(p + vec(UP));
        reg().outline(above).iter().any(|b| b[0] < 13.0 / 16.0 && b[3] > 3.0 / 16.0 && b[2] < 13.0 / 16.0 && b[5] > 3.0 / 16.0 && b[1] < 1.0 / 16.0)
    }

    /// CuttingBoardBlock.useItemOn + ToolCarvingEvent。
    fn use_cutting_board(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let carved = self.lv.home_at(p).carved;
        let stored = self.entity(p).items[0];
        let Some(s) = *h.held else {
            if let Some(t) = stored {
                self.entity(p).items[0] = None;
                self.entity(p).home().carved = false;
                if !h.creative {
                    h.give.push(t);
                }
                self.food_sound(p, "fd.block.cutting_board.remove_item", 0.25, 0.5);
            }
            return Did::Done;
        };
        // 潜行把工具插在板上当摆设
        if u.shift && stored.is_none() {
            let r = reg().item_of(s.id).map_or("", |i| i.class);
            let tool = ["TieredItem", "DiggerItem", "SwordItem", "TridentItem", "ShearsItem"].iter().any(|c| r.split('>').any(|x| x.ends_with(c)));
            if tool || s.durability() > 0 && s.max() == 1 {
                self.entity(p).items[0] = Some(s);
                self.entity(p).home().carved = true;
                if !h.creative {
                    *h.held = None;
                }
                self.food_sound(p, "fd.block.cutting_board.carve_tool", 1.0, 0.8);
                return Did::Done;
            }
        }
        if carved {
            return Did::Done;
        }
        // 放上去（板上最多一叠）
        let can_add = match stored {
            None => true,
            Some(t) => t.same(&s) && t.count < t.max(),
        };
        let is_tool = stored.is_some_and(|t| board_recipe(t.id, s.id).is_some());
        if can_add && !is_tool {
            let be = self.entity(p);
            let left = crate::item::put(&mut be.items[0], s);
            if !h.creative {
                *h.held = s.with(left);
            }
            self.food_sound(p, "fd.block.cutting_board.place_item", 1.0, 0.8);
            return Did::Done;
        }
        let Some(t) = stored else { return Did::Done };
        let Some(r) = board_recipe(t.id, s.id) else { return Did::Done };
        let f = ccw(facing_of(id));
        let fv = vec(f).as_dvec3();
        let r = &recipes("farmersdelight:cutting")[r];
        for &(out, chance) in &r.outs {
            let mut n = out.count;
            for _ in 0..out.count {
                if self.float() > chance {
                    n -= 1;
                }
            }
            if n > 0 {
                let pos = p.as_dvec3() + DVec3::new(0.5 + fv.x * 0.2, 0.2, 0.5 + fv.z * 0.2);
                self.lv.events.push(crate::level::Event::Throw { pos, vel: DVec3::new(fv.x * 0.2, 0.0, fv.z * 0.2), stack: out.with(n).unwrap() });
            }
        }
        h.wear();
        self.lv.events.push(crate::level::Event::Bits { id: t.id, pos: p.as_dvec3() + DVec3::new(0.5, 0.2, 0.5), count: 5 });
        match r.raw["sound"]["sound_id"].as_str() {
            Some(snd) => self.lv.sound(p, snd.trim_start_matches("minecraft:").to_string(), 1.0, 1.0),
            None if crate::food::itag(s.id, "c:tools/shear") || s.name() == "shears" => self.lv.sound(p, "entity.sheep.shear", 1.0, 1.0),
            None if knife(Some(s)) => self.food_sound(p, "fd.block.cutting_board.knife_cut", 0.8, 1.0),
            None => {
                let snd = reg().as_block(t.id).map(|b| b.sounds[0].to_string()).unwrap_or_else(|| "block.wood.break".into());
                self.lv.sound(p, snd, 1.0, 0.8);
            }
        }
        let be = self.entity(p);
        be.items[0] = t.with(t.count - 1);
        Did::Done
    }

    // ---------------- 方块实体每刻 ----------------

    /// AbstractStoveBlockEntity.serverTick。
    pub(crate) fn tick_fd_stove(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.items.iter().all(|s| s.is_none()) {
            return;
        }
        if self.stove_covered(p) {
            let be = self.entity(p);
            let items: Vec<Stack> = be.items.iter_mut().filter_map(|s| s.take()).collect();
            for s in items {
                self.pop(p, s);
            }
            return;
        }
        let lit = on(id, "lit");
        let mut done = Vec::new();
        let be = self.entity(p);
        let mut items = std::mem::take(&mut be.items);
        let h = be.home();
        h.cooks.resize(6, [0, 0]);
        for i in 0..6 {
            let Some(s) = items[i] else { continue };
            let c = &mut h.cooks[i];
            if c[1] == 0 {
                // 没记时长（老存档、直接塞进来的）：按营火配方补上
                c[1] = rules().campfire(s.id).map_or(600, |o| o.1 as u16);
            }
            if lit {
                c[0] += 1;
                if c[0] >= c[1] {
                    done.push(rules().campfire(s.id).map_or(s, |o| Stack::new(o.0, 1)));
                    items[i] = None;
                    *c = [0, 0];
                }
            } else if c[0] > 0 {
                c[0] = c[0].saturating_sub(2);
            }
        }
        self.entity(p).items = items;
        for s in done {
            let vel = DVec3::new(self.gauss() * 0.01, 0.1, self.gauss() * 0.01);
            self.lv.events.push(crate::level::Event::Throw { pos: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), vel, stack: s });
        }
        if lit && self.int(10) == 0 && self.lv.time % 4 == 0 {
            self.food_sound(p, "fd.block.stove.crackle", 1.0, 1.0);
        }
    }

    fn gauss(&mut self) -> f64 {
        // Box-Muller
        let a = self.float().max(1e-6) as f64;
        let b = self.float() as f64;
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }

    /// CookingPotBlockEntity.cookingTick。格子：0..6 原料，6 盛好的饭，7 容器，8 出口。
    pub(crate) fn tick_fd_pot(&mut self, p: IVec3) {
        let hot = self.heated(p, false);
        let be = self.entity(p);
        let have: Vec<BlockId> = be.items[..6].iter().flatten().map(|s| s.id).collect();
        let recipe = if hot && !have.is_empty() { recipes("farmersdelight:cooking").iter().position(|r| matches(&r.ins, &have)) } else { None };
        self.pot_step(p, hot, recipe);
    }

    fn pot_step(&mut self, p: IVec3, hot: bool, recipe: Option<usize>) {
        let list = recipes("farmersdelight:cooking");
        let be = self.entity(p);
        let fits = |meal: Slot, o: Stack| match meal {
            None => true,
            Some(m) => m.id == o.id && m.count as u32 + o.count as u32 <= 64,
        };
        let ok = recipe.filter(|&r| list[r].out.is_some_and(|o| fits(be.items[6], o)));
        let mut eject = Vec::new();
        if let Some(r) = ok {
            let rec = &list[r];
            let home = be.home();
            home.time += 1;
            home.need = rec.int("cookingtime", 200) as u16;
            if home.time >= home.need {
                home.time = 0;
                let out = rec.out.unwrap();
                home.vessel = rec.container.or_else(|| rules().remainder(out.id).map(|s| s.id)).map_or(String::new(), |c| crate::item::name(c).to_string());
                be.items[6] = Some(match be.items[6] {
                    None => out,
                    Some(m) => m.with(m.count + out.count).unwrap(),
                });
                for i in 0..6 {
                    let Some(s) = be.items[i] else { continue };
                    let left = rules().remainder(s.id).or_else(|| {
                        let n = match s.name() {
                            "powder_snow_bucket" | "axolotl_bucket" | "cod_bucket" | "pufferfish_bucket" | "salmon_bucket" | "tropical_fish_bucket" => "bucket",
                            "suspicious_stew" | "mushroom_stew" | "rabbit_stew" | "beetroot_soup" => "bowl",
                            "potion" | "splash_potion" | "lingering_potion" | "experience_bottle" => "glass_bottle",
                            _ => return None,
                        };
                        Stack::named(n, 1)
                    });
                    if let Some(l) = left {
                        eject.push(l);
                    }
                    be.items[i] = s.with(s.count - 1);
                }
            }
        } else {
            let home = be.home();
            if home.time > 0 {
                home.time = home.time.saturating_sub(2).min(home.need);
            }
        }
        // 盛饭：不用容器的直接进出口；有容器的用容器格里的
        let be = self.entity(p);
        if let Some(meal) = be.items[6] {
            let vessel = be.home.as_ref().map_or(String::new(), |h| h.vessel.clone());
            let max = meal.max();
            let out = be.items[8];
            if vessel.is_empty() && rules().remainder(meal.id).is_none() {
                let room = match out {
                    None => max,
                    Some(o) if o.id == meal.id => max.saturating_sub(o.count),
                    Some(_) => 0,
                };
                let n = meal.count.min(room);
                if n > 0 {
                    be.items[8] = Some(meal.with(out.map_or(0, |o| o.count) + n).unwrap());
                    be.items[6] = meal.with(meal.count - n);
                }
            } else if let Some(c) = be.items[7].filter(|c| !vessel.is_empty() && c.name() == vessel) {
                let room = match out {
                    None => max,
                    Some(o) if o.id == meal.id => max.saturating_sub(o.count),
                    Some(_) => 0,
                };
                let n = meal.count.min(c.count).min(room);
                if n > 0 {
                    be.items[8] = Some(meal.with(out.map_or(0, |o| o.count) + n).unwrap());
                    be.items[6] = meal.with(meal.count - n);
                    be.items[7] = c.with(c.count - n);
                }
            }
        }
        if !eject.is_empty() {
            let f = ccw(facing_of(self.get(p)));
            let fv = vec(f).as_dvec3();
            for s in eject {
                let pos = p.as_dvec3() + DVec3::new(0.5 + fv.x * 0.25, 0.7, 0.5 + fv.z * 0.25);
                self.lv.events.push(crate::level::Event::Throw { pos, vel: DVec3::new(fv.x * 0.08, 0.25, fv.z * 0.08), stack: s });
            }
        }
        if hot && self.int(10) == 0 && self.lv.time % 4 == 0 {
            let soup = self.entity(p).items[6].is_some();
            let pitch = self.float() * 0.2 + 0.9;
            self.food_sound(p, if soup { "fd.block.cooking_pot.boil_soup" } else { "fd.block.cooking_pot.boil" }, 0.5, pitch);
        }
        if hot && self.float() < 0.2 {
            let at = p.as_dvec3() + DVec3::new(0.5, 0.7, 0.5);
            self.lv.puff("bubble_pop", at, DVec3::new(0.3, 0.0, 0.3), 1);
        }
    }

    /// SkilletBlockEntity.cookingTick。
    pub(crate) fn tick_fd_skillet(&mut self, p: IVec3, id: BlockId) {
        let hot = self.heated(p, false);
        let be = self.entity(p);
        if on(id, "waterlogged") {
            if let Some(s) = be.items[0].take() {
                self.pop(p, s);
            }
            return;
        }
        if hot {
            let Some(s) = be.items[0] else {
                be.home().time = 0;
                return;
            };
            let home = be.home();
            home.time += 1;
            if home.need == 0 {
                home.need = rules().campfire(s.id).map_or(600, |o| skillet_time(o.1));
            }
            if home.time >= home.need
                && let Some((o, _)) = rules().campfire(s.id)
            {
                home.time = 0;
                be.items[0] = s.with(s.count - 1);
                let f = cw(facing_of(id));
                let fv = vec(f).as_dvec3();
                self.lv.events.push(crate::level::Event::Throw {
                    pos: p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5),
                    vel: DVec3::new(fv.x * 0.08, 0.25, fv.z * 0.08),
                    stack: Stack::new(o, 1),
                });
            }
            if self.int(10) == 0 && self.lv.time % 4 == 0 {
                let pitch = self.float() * 0.2 + 0.9;
                self.food_sound(p, "fd.block.skillet.sizzle", 0.4, pitch);
            }
        } else {
            let home = be.home();
            if home.time > 0 {
                home.time = home.time.saturating_sub(2).min(home.need);
            }
        }
    }

    /// BasketBlockEntity.pushItemsTick：每 8 刻从开口那边收一件掉落物。
    pub(crate) fn tick_fd_basket(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.data[0] > 0 {
            be.data[0] -= 1;
            if be.data[0] > 0 {
                return;
            }
        }
        if !on(id, "enabled") {
            return;
        }
        if be.items.iter().all(|s| s.is_some_and(|s| s.count >= s.max())) {
            return;
        }
        let f = facing_of(id);
        // 收的范围：自己这格加开口那边一格
        let lo = p.as_dvec3() + vec(f).as_dvec3().min(DVec3::ZERO);
        let hi = p.as_dvec3() + DVec3::ONE + vec(f).as_dvec3().max(DVec3::ZERO);
        let bb = crate::Aabb::new(lo, hi);
        for k in 0..self.lv.loose.len() {
            let l = self.lv.loose[k];
            let Some(s) = l.stack else { continue };
            if !crate::Aabb::at_feet(l.pos, 0.125, 0.25).intersects(&bb) {
                continue;
            }
            let left = crate::item::insert(&mut self.entity(p).items, s);
            if left < s.count {
                self.lv.loose[k].stack = s.with(left);
                if left == 0 {
                    self.entity(p).data[0] = 8;
                    self.analog_changed(p);
                    return;
                }
            }
        }
    }
}

/// 派切一块是什么。
fn pie_slice(id: BlockId) -> &'static str {
    match reg().block(id).name {
        "apple_pie" => "apple_pie_slice",
        "sweet_berry_cheesecake" => "sweet_berry_cheesecake_slice",
        "chocolate_pie" => "chocolate_pie_slice",
        _ => "pumpkin_pie_slice",
    }
}

/// 宴席每份是什么（饭团拼盘按剩几份换着给）。
fn feast_serving(id: BlockId, left: u32) -> &'static str {
    match reg().block(id).name {
        "roast_chicken_block" => "roast_chicken",
        "stuffed_pumpkin_block" => "stuffed_pumpkin",
        "honey_glazed_ham_block" => "honey_glazed_ham",
        "shepherds_pie_block" => "shepherds_pie",
        "gleaming_salad_block" => "gleaming_salad",
        "nachos_block" => "nachos_bowl",
        "popcorn_box" => "caramel_popcorn",
        _ => ["cod_roll", "cod_roll", "salmon_roll", "salmon_roll", "salmon_roll", "kelp_roll_slice", "kelp_roll_slice", "kelp_roll_slice"][(left as usize).clamp(1, 8) - 1],
    }
}

/// 砧板上的东西用这件工具切：第几条配方。
pub fn board_recipe(item: BlockId, tool: BlockId) -> Option<usize> {
    recipes("farmersdelight:cutting").iter().position(|r| r.ins.first().is_some_and(|i| i.contains(&item)) && r.tools.contains(&tool))
}

impl Edits<'_> {
    /// KnifeItem.onCakeInteraction：拿刀右键蛋糕切一块；插蜡烛的先变回切了一刀的蛋糕、蜡烛掉出来。
    pub(crate) fn knife_cake(&mut self, p: IVec3, id: BlockId, h: &Hand) -> Option<Did> {
        if !knife(*h.held) {
            return None;
        }
        let slice = || Stack::named("cake_slice", 1).unwrap();
        let throw = |e: &mut Self, x: f64| {
            e.lv.events.push(crate::level::Event::Throw { pos: p.as_dvec3() + DVec3::new(x, 0.2, 0.5), vel: DVec3::new(-0.05, 0.0, 0.0), stack: slice() });
        };
        if btag(id, "farmersdelight:drops_cake_slice") {
            self.set(p, set_num(base("cake"), "bites", 1));
            for s in self.drops(p, id, None) {
                self.pop(p, s);
            }
            throw(self, 0.0);
        } else if named(id, "cake") {
            let bites = num(id, "bites");
            self.set(p, if bites < 6 { set_num(id, "bites", bites + 1) } else { AIR });
            throw(self, bites as f64 * 0.1);
        } else {
            return None;
        }
        self.food_sound(p, "fd.block.food.slice", 0.8, 0.8);
        Some(Did::Done)
    }
}

/// 农夫乐事的掉落修改（loot_modifiers）：刀割草、熟小麦、熟稻穗、沙地灌木出稻草；刀拆蛋糕、派按剩下的掉切块。
pub(crate) fn extra_drops(id: BlockId, tool: Slot, random: &mut dyn FnMut() -> f64, out: &mut Vec<Stack>) {
    // EnamelBasinBlock.getDrops：盆里的油一起掉
    if kind(id) == Kind::KcBasin && num(id, "oil_count") > 0 {
        out.extend(Stack::named("oil", num(id, "oil_count") as u8));
    }
    super::kc::deco_drops(id, out);
    // 沉浸工程 hemp_from_grass / hemp_from_tall_grass：不用剪刀打草一成掉大麻种子
    if matches!(reg().block(id).name, "short_grass" | "tall_grass") && !tool.is_some_and(|s| super::itag(s.id, "c:tools/shear") || s.name() == "shears") && random() < 0.1 {
        out.extend(Stack::named("seed", 1));
    }
    if !knife(tool) {
        return;
    }
    let n = reg().block(id).name;
    let straw = match n {
        "short_grass" | "tall_grass" => random() < 0.2,
        "sandy_shrub" => random() < 0.3,
        "wheat" => num(id, "age") == 7,
        "rice_panicles" => num(id, "age") == 3,
        _ => false,
    };
    if straw {
        out.extend(Stack::named("straw", 1));
    }
    let slices = match kind(id) {
        Kind::Cake => Some(("cake_slice", 7 - num(id, "bites"))),
        Kind::FdPie => Some((pie_slice(id), 4 - num(id, "bites"))),
        _ => None,
    };
    if let Some((s, k)) = slices.filter(|s| s.1 > 0) {
        out.extend(Stack::named(s, k as u8));
    }
}

/// SkilletBlock.getSkilletCookingTime：原来的两成，最少 3 秒。
fn skillet_time(time: u16) -> u16 {
    ((((time as i32 / 20) as f32 * 0.2) as u16) * 20).clamp(60, time.max(60))
}

/// CornCrop.getGrowUpperAge：下半截长到 4 龄才冒上半截。
const CORN_UPPER_AGE: u32 = 4;

impl Edits<'_> {
    /// HighCropBlock.isValidBonemealTarget / performBonemeal：下半截长满了接着催上半截（没有就长出来，余下的龄数给它）。
    fn corn_meal(&mut self, p: IVec3, id: BlockId) -> bool {
        let up = p + vec(UP);
        let top = self.get(up);
        let valid = if kind(top) == Kind::CdCorn { num(top, "age") < 7 } else { !on(id, "upper") || num(id, "age") < 7 };
        if !valid {
            return false;
        }
        let grow = (num(id, "age") + 2 + self.int(4) as u32).min(15);
        if grow <= 7 {
            self.set(p, set_num(id, "age", grow));
            return true;
        }
        self.set(p, set_num(id, "age", 7));
        if on(id, "upper") {
            return true;
        }
        if kind(top) == Kind::CdCorn {
            self.corn_meal(up, top);
        } else {
            let fresh = withb(reg().block(id).base, "upper", true);
            if self.survives(fresh, up) && top == AIR {
                self.set(up, set_num(fresh, "age", grow - 8));
            }
        }
        true
    }
}
