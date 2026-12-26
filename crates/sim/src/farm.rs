//! 农夫琐事2 的方块那一半：粪便、杂草、饲料槽、鸡笼、下的蛋、喂食器、地上的桶、镰刀、熟肥、收获奖励。
//! 数值固定用它的“超级琐事”档。动物那一半在 mob/farm.rs。
//!
//! 和原模组的做法不一样的地方（结果一样）：饲料槽不再每 8 刻自己醒一次去找漏斗，改成漏斗来推；桶里装什么全写在方块状态里，没有方块实体。

use crate::item::{Slot, Stack};
use crate::level::{BlockEntity, Event, Kind, kind};
use crate::place::{DOWN, Edits, HORIZONTAL, UP, Use, base, cw, facing_of, named, num, on, vec, with, withb};
use crate::uses::{Did, Hand, Menu};
use glam::{DVec3, IVec3};
use world::blocks::{flag, reg};
use world::{AIR, BlockId};

/// 饿一次隔多久、饿着多久掉一次血、掉几点。
pub const HUNGER: u32 = 6000;
pub const STARVE: u32 = 6000;
/// 鸡最多多饱。
pub const CHICKEN_FULL: u16 = 5;
const CAGE_EGG: u32 = 9000;
const HATCH: u64 = 24000;
const BOUNTY: [f32; 2] = [0.06, 0.18];
/// 耕地每次随机刻长草的机会：五百一十二分之一。
const WEEDS: i32 = 512;

pub const SEEDS: &[&str] = &["wheat_seeds", "melon_seeds", "pumpkin_seeds", "beetroot_seeds", "torchflower_seeds", "pitcher_pod"];
pub const ROOTS: &[&str] = &["carrot", "potato", "beetroot"];

/// 这东西是哪种槽里的饲料。
pub fn feed(name: &str) -> Option<&'static str> {
    match name {
        "wheat" => Some("hay"),
        n if ROOTS.contains(&n) => Some("pig"),
        n if SEEDS.contains(&n) => Some("chicken"),
        _ => None,
    }
}

/// 鸡笼物品里装着的鸡：饱几分、血（半点一格）。0 = 空笼子。
pub fn cage_tag(food: u16, health: f32) -> u32 {
    1 << 31 | (food as u32) << 8 | ((health * 2.0).ceil() as u32).clamp(1, 255)
}

fn caged(tag: u32) -> Option<(u16, u16)> {
    (tag >> 31 == 1).then_some(((tag >> 8 & 255) as u16, (tag & 255) as u16))
}

/// 桶里是什么、几份：(内容, 份数)。不是桶返回 None。
pub fn bucket_of(name: &str) -> Option<(&'static str, u32)> {
    Some(match name {
        "bucket" => ("empty", 0),
        "milk_bucket" => ("milk", 3),
        "water_bucket" => ("water", 3),
        "lava_bucket" => ("lava", 3),
        "powder_snow_bucket" => ("powder_snow", 3),
        "partial_milk_bucket_1" => ("milk", 1),
        "partial_milk_bucket_2" => ("milk", 2),
        "partial_water_bucket_1" => ("water", 1),
        "partial_water_bucket_2" => ("water", 2),
        _ => return None,
    })
}

pub fn bucket_name(content: &str, n: u32) -> &'static str {
    match (content, n) {
        (_, 0) => "bucket",
        ("milk", 1) => "partial_milk_bucket_1",
        ("milk", 2) => "partial_milk_bucket_2",
        ("milk", _) => "milk_bucket",
        ("water", 1) => "partial_water_bucket_1",
        ("water", 2) => "partial_water_bucket_2",
        ("water", _) => "water_bucket",
        ("lava", _) => "lava_bucket",
        _ => "powder_snow_bucket",
    }
}

/// 放在地上的桶 → (内容, 份数)。
pub fn placed(id: BlockId) -> Option<(&'static str, u32)> {
    (kind(id) == Kind::Bucket).then(|| (reg().get(id, "content").unwrap(), num(id, "level")))
}

pub fn placed_id(content: &str, n: u32) -> BlockId {
    if n == 0 { base("placed_bucket") } else { with(with(base("placed_bucket"), "content", content), "level", &n.to_string()) }
}

/// 同一条长槽的另一半在哪。
fn partner(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId) -> Option<IVec3> {
    let side = cw(facing_of(id));
    let q = match reg().get(id, "connection")? {
        "right" => p + vec(side),
        "left" => p - vec(side),
        _ => return None,
    };
    joins(get(q), id).then_some(q)
}

fn joins(n: BlockId, id: BlockId) -> bool {
    kind(n) == Kind::Trough && facing_of(n) / 2 == facing_of(id) / 2
}

/// 槽里有没有这种饲料；有就返回吃掉一份以后哪格变成什么。
pub fn serving(get: &dyn Fn(IVec3) -> BlockId, p: IVec3, want: &str) -> Option<(IVec3, BlockId)> {
    let id = get(p);
    if kind(id) != Kind::Trough {
        return None;
    }
    let has = |id: BlockId| reg().is(id, "feed_type", want) && num(id, "level") > 0;
    let q = if has(id) { p } else { partner(get, p, id).filter(|&q| has(get(q)))? };
    let id = get(q);
    let n = num(id, "level") - 1;
    let id = with(id, "level", &n.to_string());
    Some((q, if n == 0 { with(id, "feed_type", "empty") } else { id }))
}

/// 熟没熟、熟了主要收什么。
fn ripe(id: BlockId) -> Option<&'static str> {
    let (name, max, crop) = match reg().block(id).name {
        "wheat" => ("age", 7, "wheat"),
        "carrots" => ("age", 7, "carrot"),
        "potatoes" => ("age", 7, "potato"),
        "beetroots" => ("age", 3, "beetroot"),
        "pitcher_crop" => ("age", 4, "pitcher_plant"),
        "pumpkin_stem" | "melon_stem" => ("age", 7, ""),
        "attached_pumpkin_stem" | "attached_melon_stem" => return Some(""),
        _ => return None,
    };
    (num(id, name) >= max).then_some(crop)
}

/// 镰刀割多大一块。
pub fn sickle(name: &str) -> Option<i32> {
    Some(match name.strip_suffix("_sickle")? {
        "wooden" => 2,
        "golden" | "diamond" => 4,
        _ => 3,
    })
}

/// 骨粉催到倒数第二段就停：返回 (现在几, 最多几)。
fn limit(id: BlockId) -> Option<(u32, u32)> {
    match kind(id) {
        Kind::Crop => Some((num(id, "age"), crate::grow::max_age(id) - 1)),
        Kind::Stem if reg().block(id).has("age") => Some((num(id, "age"), 6)),
        Kind::Pitcher => Some((num(id, "age"), 3)),
        _ => None,
    }
}

/// 装没装农夫琐事2（`world::old`）。没装时庄稼、堆肥桶、桶和蛋照原版（openspec 变更 vanilla-livestock）。
pub fn installed() -> bool {
    world::old::on("farmers_dislikes")
}

/// 堆满的堆肥桶出什么：熟肥；没装农夫琐事2 时是原版的骨粉。
pub(crate) fn compost() -> Option<Stack> {
    Stack::named("mature_compost", 1).or_else(|| Stack::named("bone_meal", 1))
}

impl Edits<'_> {
    pub(crate) fn note(&mut self, key: &'static str, args: Vec<String>) {
        self.lv.events.push(Event::Note { key, args });
    }

    pub(crate) fn tip(&mut self, key: &'static str) {
        self.lv.events.push(Event::Tip { key, pos: None });
    }

    /// 右键这些方块。
    pub(crate) fn use_farm(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let name = h.held.map_or("", |s| s.name());
        match kind(id) {
            Kind::Trough => {
                let Some(f) = feed(name) else { return Did::Pass };
                if self.fill_trough(p, id, f) {
                    h.spend();
                    Did::Done
                } else {
                    Did::Pass
                }
            }
            Kind::Cage => Did::Open(Menu::Cage(p)),
            Kind::Feeder => {
                let n = num(id, "fill");
                if name == "sugar_syrup" {
                    if n >= 3 {
                        self.note("farm.msg.bee_feeder_full", Vec::new());
                    } else {
                        self.set(p, with(id, "fill", &(n + 1).to_string()));
                        h.trade(Stack::named("glass_bottle", 1));
                        self.lv.sound(p, "item.bottle.empty", 0.7, 1.0);
                    }
                    return Did::Done;
                }
                if h.held.is_some() {
                    return Did::Pass;
                }
                self.note("farm.msg.bee_feeder.fill", vec![n.to_string(), "3".into()]);
                Did::Done
            }
            Kind::Bucket => self.use_bucket_block(p, id, u, h),
            _ => Did::Pass,
        }
    }

    fn use_bucket_block(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let Some((what, n)) = placed(id) else { return Did::Pass };
        let name = h.held.map_or("", |s| s.name());
        let mut turn = |e: &mut Self, what: &str, n: u32, give: &str, sound: &str| {
            e.set(p, placed_id(what, n));
            h.trade(Stack::named(give, 1));
            e.lv.sound(p, sound, 0.7, 1.0);
            Did::Done
        };
        let room = |c: &str| n < 3 && (n == 0 || what == c);
        match (name, what) {
            ("", _) if u.shift => {
                self.set(p, AIR);
                h.give.extend(Stack::named(bucket_name(what, n), 1));
                self.lv.sound(p, "block.lantern.break", 0.5, 1.3);
                Did::Done
            }
            ("glass_bottle", "milk") => turn(self, "milk", n - 1, "milk_bottle", "item.bottle.fill"),
            ("glass_bottle", "water") => turn(self, "water", n - 1, "water_bottle", "item.bottle.fill"),
            ("water_bottle", _) if room("water") => turn(self, "water", n + 1, "glass_bottle", "item.bottle.empty"),
            ("milk_bottle", _) if room("milk") => turn(self, "milk", n + 1, "glass_bottle", "item.bottle.empty"),
            _ => match bucket_of(name) {
                Some((c, k)) if (k == 0) != (n == 0) => turn(self, c, k, bucket_name(what, n), "item.bucket.fill"),
                _ => {
                    self.note("farm.msg.placed_bucket.status", vec![format!("@item.minecraft.{}", bucket_name(what, n)), n.to_string(), "3".into()]);
                    Did::Done
                }
            },
        }
    }

    /// 往槽里加一层；自己满了加到连着的那格。
    pub(crate) fn fill_trough(&mut self, p: IVec3, id: BlockId, f: &'static str) -> bool {
        let other = partner(&|q| self.get(q), p, id);
        let takes = |id: BlockId| reg().is(id, "feed_type", "empty") || reg().is(id, "feed_type", f);
        if !takes(id) || other.is_some_and(|q| !takes(self.get(q))) {
            return false;
        }
        let Some(q) = [Some(p), other].into_iter().flatten().find(|&q| num(self.get(q), "level") < 4) else { return false };
        let s = self.get(q);
        self.set(q, with(with(s, "feed_type", f), "level", &(num(s, "level") + 1).to_string()));
        self.lv.sound(q, "block.composter.fill_success", 0.7, 1.0);
        true
    }

    /// 这格槽该跟哪边连。
    pub(crate) fn trough_state(&self, id: BlockId, p: IVec3) -> BlockId {
        let side = cw(facing_of(id));
        let c = if joins(self.get(p + vec(side)), id) {
            "right"
        } else if joins(self.get(p - vec(side)), id) {
            "left"
        } else {
            "single"
        };
        with(id, "connection", c)
    }

    /// 放槽：只能两格连一条，插在两条中间、接到已经成对的上面都不行。
    pub(crate) fn trough_placement(&self, id: BlockId, p: IVec3) -> Option<BlockId> {
        let side = cw(facing_of(id));
        let [a, b] = [p + vec(side), p - vec(side)].map(|q| Some(self.get(q)).filter(|&n| joins(n, id)));
        if a.is_some() && b.is_some() || a.or(b).is_some_and(|n| !reg().is(n, "connection", "single")) {
            return None;
        }
        Some(self.trough_state(id, p))
    }

    /// 漏斗 p 旁边（下、四周）有没有槽、堆肥桶要补：一次一份。
    pub(crate) fn hopper_feed(&mut self, p: IVec3) -> bool {
        if !installed() {
            return false;
        }
        for d in [DOWN, HORIZONTAL[0], HORIZONTAL[1], HORIZONTAL[2], HORIZONTAL[3]] {
            let q = p + vec(d);
            let id = self.get(q);
            if kind(id) != Kind::Trough {
                continue;
            }
            for i in 0..5 {
                let Some(s) = self.entity(p).items[i] else { continue };
                if feed(s.name()).is_some_and(|f| self.fill_trough(q, id, f)) {
                    self.entity(p).items[i] = s.with(s.count - 1);
                    return true;
                }
            }
        }
        false
    }

    // ---------------- 鸡笼 ----------------

    /// 笼子刚放下：里面有鸡就接着养。
    pub(crate) fn settle_cage(&mut self, p: IVec3, tag: u32) {
        let Some((food, health)) = caged(tag) else { return };
        let egg = self.cage_egg(food);
        let be = self.entity(p);
        (be.data[0], be.data[1]) = (food.min(CHICKEN_FULL), health);
        be.total = [HUNGER as u16, STARVE as u16, egg, 0];
        let id = self.get(p);
        self.set(p, withb(id, "occupied", true));
    }

    fn cage_egg(&mut self, food: u16) -> u16 {
        let n = CAGE_EGG + self.int(CAGE_EGG as i32 + 1) as u32;
        (if food == 1 { n * 2 } else { n }) as u16
    }

    /// 每 100 刻一次：吃、饿、拉、下蛋。
    pub(crate) fn tick_cage(&mut self, p: IVec3, id: BlockId) {
        self.lv.schedule(p, 100, 0, false);
        if !on(id, "occupied") {
            return;
        }
        let loud = if self.entity(p).data[0] < 2 { 3 } else { 6 };
        let (a, b) = (self.int(loud), self.float());
        if a < 2 {
            self.lv.sound(p, "entity.chicken.ambient", 0.7, 0.9 + b * 0.2);
        }
        let be = self.entity(p);
        let was = be.clone();
        fn put(slot: &mut Slot, name: &str) -> bool {
            Stack::named(name, 1).is_some_and(|s| crate::item::put(slot, s) == 0)
        }
        if be.data[0] < CHICKEN_FULL
            && let Some(s) = be.items[0].filter(|s| SEEDS.contains(&s.name()))
        {
            be.items[0] = s.with(s.count - 1);
            be.data[0] += 1;
        }
        be.total[0] = be.total[0].saturating_sub(100);
        if be.total[0] == 0 {
            be.total[0] = HUNGER as u16;
            if be.data[0] > 0 {
                be.data[0] -= 1;
                put(&mut be.items[2], "dung_block");
            }
        }
        let mut dead = false;
        if be.data[0] == 0 {
            be.total[1] = be.total[1].saturating_sub(100);
            if be.total[1] == 0 {
                be.total[1] = STARVE as u16;
                be.data[1] = be.data[1].saturating_sub(4);
                dead = be.data[1] == 0;
            }
        } else {
            be.total[1] = STARVE as u16;
            be.total[2] = be.total[2].saturating_sub(100);
            if be.total[2] == 0 && put(&mut be.items[1], "egg") {
                let food = be.data[0];
                let next = self.cage_egg(food);
                self.entity(p).total[2] = next;
            }
        }
        if dead {
            self.lv.sound(p, "entity.chicken.death", 0.8, 1.0);
            self.lv.puff("smoke", p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5), DVec3::new(0.2, 0.25, 0.2), 8);
            for n in ["feather", "chicken"] {
                if let Some(s) = Stack::named(n, 1) {
                    self.pop(p, s);
                }
            }
            self.set(p, withb(id, "occupied", false));
        }
        if self.entity(p).items != was.items {
            self.inventory_changed(p);
        }
    }

    /// 笼子拆了：鸡放出来。
    pub(crate) fn free_hen(&mut self, p: IVec3, be: &BlockEntity) {
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.05, 0.5);
        self.lv.events.push(Event::Hen { pos, food: be.data[0] as u8, health: be.data[1] as f32 / 2.0 });
    }

    // ---------------- 蛋 ----------------

    /// 一段孵完了：只有放在干草块上才孵。
    pub(crate) fn hatch(&mut self, p: IVec3, id: BlockId) {
        if !named(self.get(p + vec(DOWN)), "hay_block") {
            self.lv.schedule(p, 1200, 0, false);
            return;
        }
        let (n, pitch) = (num(id, "hatch"), 0.95 + self.float() * 0.1);
        if n < 2 {
            self.lv.sound(p, "entity.turtle.egg_crack", 0.65, pitch);
            self.set(p, with(id, "hatch", &(n + 1).to_string()));
            self.lv.schedule(p, HATCH, 0, false);
            return;
        }
        self.lv.sound(p, "entity.turtle.egg_hatch", 0.8, pitch);
        self.set(p, AIR);
        for k in 0..num(id, "eggs") {
            self.lv.events.push(Event::Chick { pos: p.as_dvec3() + DVec3::new(0.3 + k as f64 * 0.2, 0.0, 0.3) });
        }
    }

    /// 碎一个蛋。
    pub fn crush_egg(&mut self, p: IVec3) {
        let id = self.get(p);
        if kind(id) != Kind::LaidEgg {
            return;
        }
        let (n, pitch) = (num(id, "eggs"), 0.9 + self.float() * 0.2);
        self.lv.sound(p, "entity.turtle.egg_break", 0.7, pitch);
        self.lv.events.push(Event::Broke { pos: p, id });
        self.set(p, if n > 1 { with(id, "eggs", &(n - 1).to_string()) } else { AIR });
    }

    /// 站在蛋上。
    pub(crate) fn trample(&mut self) {
        for i in 0..self.lv.bodies.len() {
            let b = self.lv.bodies[i];
            if !b.living || !b.on_ground || b.shift || b.hen {
                continue;
            }
            let c = (b.bbox.min + b.bbox.max) * 0.5;
            let p = DVec3::new(c.x, b.bbox.min.y - 0.1, c.z).floor().as_ivec3();
            if kind(self.get(p)) == Kind::LaidEgg && self.int(100) == 0 {
                self.crush_egg(p);
            }
        }
    }

    /// 潜行右键把鸡蛋摆到地上（同一格最多四个）。
    fn lay(&mut self, u: &Use) -> bool {
        let here = self.get(u.pos);
        let stack = |id: BlockId| kind(id) == Kind::LaidEgg && num(id, "eggs") < 4;
        let free = |id: BlockId| id == AIR || reg().state(id).flag(flag::REPLACEABLE) && reg().state(id).fluid == 0;
        let p = if stack(here) || free(here) { u.pos } else { u.pos + vec(u.face) };
        let id = self.get(p);
        let new = if stack(id) {
            with(id, "eggs", &(num(id, "eggs") + 1).to_string())
        } else if free(id) && self.center(p + vec(DOWN), UP) {
            base("laid_chicken_egg")
        } else {
            return false;
        };
        self.set(p, new);
        self.lv.sound(p, "entity.turtle.egg_break", 0.55, 1.25);
        true
    }

    // ---------------- 种田 ----------------

    /// 耕地上长出杂草：空着的、庄稼还没长到六成的。
    pub(crate) fn weed(&mut self, p: IVec3) {
        if !installed() || self.int(WEEDS) != 0 {
            return;
        }
        let id = self.get(p);
        let young = match limit(id) {
            Some((age, max)) => age as f32 <= (max + 1) as f32 * 0.6 && !reg().is(id, "half", "upper"),
            None => id == AIR,
        };
        let w = base(if self.int(5) == 0 { "fern_weeds" } else { "short_weeds" });
        if young && self.survives(w, p) {
            self.set(p, w);
        }
    }

    /// 骨粉最多催到倒数第二段。返回 false = 已经到头，不给催。
    pub(crate) fn may_boost(&mut self, p: IVec3) -> bool {
        !installed() || limit(self.get(p)).is_none_or(|(age, max)| age < max)
    }

    /// 催过头了退回倒数第二段；到了倒数第二段返回 true。
    pub(crate) fn hold_back(&mut self, p: IVec3) -> bool {
        if !installed() {
            return false;
        }
        let id = self.get(p);
        let Some((age, max)) = limit(id) else { return false };
        if age > max {
            self.set(p, with(id, "age", &max.to_string()));
            let up = p + vec(UP);
            if reg().same_block(self.get(up), id) {
                self.set(up, with(self.get(up), "age", &max.to_string()));
            }
        }
        age >= max
    }

    /// 熟肥：点在耕地、地里的庄稼上，3×3 一起催一次，下次收成更好。
    fn compost_field(&mut self, p: IVec3) -> bool {
        let soil = |e: &Self, q: IVec3| kind(e.get(q)) == Kind::Farmland;
        let Some(c) = (0..3).map(|k| p - IVec3::Y * k).find(|&q| soil(self, q)) else { return false };
        let mut full = false;
        for x in -1..=1 {
            for z in -1..=1 {
                let q = c + IVec3::new(x, 0, z);
                if !soil(self, q) {
                    continue;
                }
                self.lv.fertile.insert(q);
                let crop = q + IVec3::Y;
                if limit(self.get(crop)).is_some() {
                    self.bone_meal_on(crop);
                    full |= self.hold_back(crop);
                }
            }
        }
        self.lv.sound(c, "item.bone_meal.use", 1.0, 0.9);
        self.lv.puff("happy", c.as_dvec3() + DVec3::new(0.5, 1.1, 0.5), DVec3::new(1.25, 0.2, 1.25), 12);
        if full {
            self.note("farm.msg.crop_final_stage_natural", Vec::new());
        }
        true
    }

    /// 收了一株熟的：偶尔多给一份，施过熟肥的机会更大（用掉那份肥）。
    fn bounty(&mut self, p: IVec3, crop: &str) -> Option<Stack> {
        let rich = self.lv.fertile.remove(&(p + vec(DOWN)));
        self.tip("farm.msg.first_harvest");
        if self.float() >= BOUNTY[rich as usize] {
            return None;
        }
        self.lv.puff("happy", p.as_dvec3() + DVec3::new(0.5, 0.8, 0.5), DVec3::new(0.25, 0.2, 0.25), 5);
        self.lv.sound(p, "entity.player.levelup", 0.8, 1.35);
        Stack::named(crop, 1)
    }

    /// 玩家亲手挖掉一格（生存）。
    pub(crate) fn reaped(&mut self, p: IVec3, id: BlockId) {
        if !installed() {
            return;
        }
        if kind(id) == Kind::Dung && on(id, "natural") {
            self.tip("farm.msg.first_mature_compost");
        }
        if let Some(crop) = ripe(id)
            && let Some(s) = self.bounty(p, crop)
        {
            self.pop(p, s);
        }
    }

    /// 镰刀：一次割一片熟的，东西直接进背包。
    fn reap(&mut self, p: IVec3, n: i32, h: &mut Hand) -> bool {
        let ready = |e: &Self, q: IVec3| ["wheat", "carrots", "potatoes", "beetroots"].contains(&reg().block(e.get(q)).name) && ripe(e.get(q)).is_some();
        if !ready(self, p) {
            return false;
        }
        let cells = |s: i32| (s..s + n).flat_map(move |x| (s..s + n).map(move |z| p + IVec3::new(x, 0, z)));
        // 边长是双数时挑割得最多的摆法
        let start = if n % 2 == 1 {
            -(n / 2)
        } else {
            let count = |s: i32| cells(s).filter(|&q| ready(self, q)).count();
            (1 - n..=0).rev().max_by_key(|&s| count(s)).unwrap()
        };
        let mut lucky = false;
        for q in cells(start) {
            if h.held.is_none() {
                break;
            }
            if !ready(self, q) {
                continue;
            }
            let id = self.get(q);
            let loot = self.drops(q, id, *h.held);
            self.set(q, AIR);
            h.give.extend(loot);
            let more = self.bounty(q, ripe(id).unwrap());
            lucky |= more.is_some();
            h.give.extend(more);
            h.wear();
        }
        self.lv.sound(p, "block.crop.break", 0.9, if lucky { 1.25 } else { 1.0 });
        true
    }

    /// 拿着这些东西点方块。
    pub(crate) fn farm_item(&mut self, u: &Use, name: &str, h: &mut Hand) -> bool {
        if !installed() {
            return false;
        }
        if name == "mature_compost" {
            let ok = self.compost_field(u.pos);
            if ok {
                h.spend();
            }
            return ok;
        }
        if let Some(n) = sickle(name) {
            return self.reap(u.pos, n, h);
        }
        if name == "egg" && u.shift {
            let ok = self.lay(u);
            if ok {
                h.spend();
            }
            return ok;
        }
        if u.shift
            && u.face == UP
            && let Some((what, n)) = bucket_of(name)
        {
            let id = self.get(u.pos);
            let free = |id: BlockId| id == AIR || reg().state(id).flag(flag::REPLACEABLE);
            let p = if free(id) { u.pos } else { u.pos + vec(UP) };
            if !free(self.get(p)) || reg().state(self.get(p)).fluid != 0 || !self.center(p + vec(DOWN), UP) {
                return false;
            }
            self.set(p, placed_id(what, n));
            h.spend();
            self.lv.sound(p, "block.lantern.place", 0.7, 1.3);
            return true;
        }
        false
    }

    // ---------------- 老鼠翻箱子 ----------------

    /// 箱子里老鼠想吃的格子。
    pub fn tempting(be: &BlockEntity) -> Option<usize> {
        be.items.iter().position(|s| s.is_some_and(|s| rat_food(s.name())))
    }

    /// 老鼠翻完了：一格东西没了，偶尔留下点别的。
    pub fn pilfer(&mut self, p: IVec3) {
        if !matches!(kind(self.get(p)), Kind::Chest | Kind::TrappedChest | Kind::Barrel) {
            return;
        }
        let full: Vec<usize> = self.entity(p).items.iter().enumerate().filter(|(_, s)| s.is_some_and(|s| rat_food(s.name()))).map(|(i, _)| i).collect();
        if full.is_empty() {
            return;
        }
        let i = full[self.int(full.len() as i32) as usize];
        // 0.05% 钻石，85% 什么都没有，11% 铁粒，4% 金粒
        let (a, b) = (self.float(), self.float());
        let gift = if a < 0.0005 {
            Stack::named("diamond", 1)
        } else if b < 0.85 {
            None
        } else if b < 0.96 {
            Stack::named("iron_nugget", 1 + self.int(3) as u8)
        } else {
            Stack::named("gold_nugget", 1 + self.int(2) as u8)
        };
        // 一整叠都没了
        self.entity(p).items[i] = gift;
        if let Some(g) = gift {
            let (n, pitch) = match g.name() {
                "diamond" => (8, 1.8),
                "gold_nugget" => (5, 1.35),
                _ => (3, 1.35),
            };
            self.lv.puff("happy", p.as_dvec3() + DVec3::new(0.5, 1.1, 0.5), DVec3::new(0.25, 0.15, 0.25), n);
            self.lv.sound(p, "block.note_block.chime", 0.35, pitch);
        }
        self.lv.events.push(Event::Tip { key: "farm.msg.first_rat_raid", pos: Some((p, 32.0)) });
        self.inventory_changed(p);
        self.flush();
    }

    /// 漏斗从堆肥桶下面抽熟肥。
    pub(crate) fn pull_compost(&mut self, hopper: IVec3, q: IVec3) -> bool {
        let id = self.get(q);
        if kind(id) != Kind::Composter || num(id, "level") != 8 {
            return false;
        }
        let Some(s) = compost() else { return false };
        if crate::item::insert(&mut self.entity(hopper).items, s) != 0 {
            return false;
        }
        self.set(q, with(id, "level", "0"));
        self.lv.sound(q, "block.composter.empty", 1.0, 1.0);
        true
    }
}

/// 老鼠吃的：能吃的东西，还有皮革、马鞍、书本纸张这些。
pub fn rat_food(name: &str) -> bool {
    crate::vitals::food(name).is_some() && !name.contains("_bucket") && name != "water_bottle"
        || matches!(name, "leather" | "rabbit_hide" | "saddle" | "item_frame" | "glow_item_frame" | "paper" | "book" | "writable_book" | "written_book")
}
