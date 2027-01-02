//! 会随时间变的：作物生长、草蔓延、树叶凋落、铜生锈、火烧、冰雪融化；骨粉。全部照原版各方块类的 randomTick / performBonemeal。

use crate::gamerules::Rule;
use crate::level::{Kind, View, kind, roll, roll_float, roll_int};
use crate::place::{DOWN, E, Edits, HORIZONTAL, N, S, UP, W, base, ccw, cw, dir_named, face, facing_of, named, num, on, tag, vec, with, withb};
use crate::rules::rules;
use crate::sweep::Route;
use glam::IVec3;
use world::blocks::{DIR_NAMES, Support, flag, fluid, opposite, reg};
use world::growing::Growing;
use world::{AIR, BlockId, DIRT};

fn set_num(id: BlockId, p: &str, v: u32) -> BlockId {
    with(id, p, &v.to_string())
}

fn fire_odds(id: BlockId) -> (u8, u8) {
    let b = reg().block(id);
    if on(id, "waterlogged") { (0, 0) } else { (b.ignite, b.burn) }
}

/// 作物长到头是几。
pub(crate) fn max_age(id: BlockId) -> u32 {
    match reg().block(id).name {
        "torchflower_crop" => 2,
        "pitcher_crop" => 4,
        // 其余按 age 属性最大的那个值（模组作物各不一样）
        _ => reg().block(id).props.iter().find(|p| p.name == "age").and_then(|p| p.values.iter().filter_map(|v| v.parse().ok()).max()).unwrap_or(7),
    }
}

/// 掷出来的数挑中区段里的哪一格。
#[inline]
fn picked(r: u32) -> [usize; 3] {
    [r & 15, r >> 4 & 15, r >> 8 & 15].map(|v| v as usize)
}

/// 海带、洞穴藤蔓挑中一次长一节的机会。
const KELP_ODDS: f32 = 0.14;
const CAVE_VINES_ODDS: f32 = 0.1;

/// 随机刻只读世界就能说准的那些（[`Edits::sweep`] 看的那一步用）。
struct Growth<'a> {
    world: &'a dyn View,
    height: world::LevelHeight,
    speed: i32,
    /// 天黑了多少。
    dark: u8,
    /// 规则 `spread_vines`：关着时藤蔓连随机数都不掷。
    vines: bool,
}

impl Growth<'_> {
    fn get(&self, p: IVec3) -> BlockId {
        if self.height.contains(p.y) { self.world.block(p) } else { AIR }
    }

    /// 这一列这一刻肯定什么也不会变：照 [`Edits::tick_column`] 同样的随机数，挑中的格子都不会变，或者 [`Self::rests`]。
    fn idle(&self, (x, z): (i32, i32), cells: Option<&Growing>, mut dice: u64, deep: bool) -> bool {
        // 没有每格一位的那份，要一格一格问
        let Some(g) = cells else { return !self.world.loaded(x, z) };
        for ((i, c), (layers, _)) in g.sections().zip(g.by_layer()) {
            for _ in 0..self.speed {
                let [lx, ly, lz] = picked(roll(&mut dice));
                if layers >> ly & 1 == 0 || !world::growing::has(c, world::idx(lx, ly, lz)) {
                    continue;
                }
                let p = IVec3::new(x * 16 + lx as i32, self.height.section_y(i) * 16 + ly as i32, z * 16 + lz as i32);
                if !(deep && self.rests(p, &mut dice)) {
                    // 没加载的列不走
                    return !self.world.loaded(x, z);
                }
            }
        }
        true
    }

    /// 挑中了也没事：四周长满了的草、不会掉的树叶、晒不化的雪和冰、这一次没轮到长的藤蔓这些，野外挑中的绝大多数是这几样。
    /// 用掉的随机数和 [`Edits::random_tick`] 一样多；最多往旁边看一格。别的一律说有事，交给 [`Edits::random_tick`]。
    fn rests(&self, p: IVec3, dice: &mut u64) -> bool {
        let id = self.get(p);
        if crate::behavior::overridden(id, crate::behavior::over::RANDOM_TICK) {
            return false;
        }
        match kind(id) {
            Kind::Grass => self.grass_rests(p, dice),
            Kind::Leaves => on(id, "persistent") || num(id, "distance") != 7,
            Kind::Snow => self.world.light(p)[1] <= 11,
            Kind::Ice => self.world.light(p)[1] as i32 <= 11 - reg().state(id).dampen as i32,
            Kind::Vine => !self.vines || roll_int(dice, 4) != 0,
            Kind::Kelp => num(id, "age") >= 25 || roll_float(dice) >= KELP_ODDS,
            Kind::CaveVines => num(id, "age") >= 25 || roll_float(dice) >= CAVE_VINES_ODDS,
            Kind::Bamboo => num(id, "stage") != 0 || roll_int(dice, 3) != 0,
            _ => false,
        }
    }

    fn grass_rests(&self, p: IVec3, dice: &mut u64) -> bool {
        let get = |q: IVec3| self.get(q);
        if !grass_lives(&get, p) {
            return false;
        }
        let [sky, block] = self.world.light(p + vec(UP));
        if sky.saturating_sub(self.dark).max(block) < 9 {
            return true;
        }
        let mut int = |n: i32| roll_int(dice, n);
        (0..4).all(|_| {
            let q = p + IVec3::new(int(3) - 1, int(5) - 3, int(3) - 1);
            get(q) != DIRT || !grass_lives(&get, q) || reg().state(get(q + vec(UP))).fluid & fluid::WATER != 0
        })
    }
}

/// SpreadingSnowyBlock.canStayAlive：上面盖没盖住。
fn grass_lives(get: &impl Fn(IVec3) -> BlockId, p: IVec3) -> bool {
    let r = reg();
    let n = get(p + vec(UP));
    if n == AIR || named(n, "snow") && num(n, "layers") == 1 {
        return true;
    }
    let s = r.state(n);
    if s.fluid_amount() == 8 {
        return false;
    }
    // 草方块自己的形状不算（原版 useShapeForLightOcclusion = false），只看上面那个盖没盖满
    s.dampen < 15 && !r.cover_full(r.state(AIR).occ[UP], s.occ[DOWN])
}

impl Edits<'_> {
    /// 这一刻随机刻、降水要走的列：`centers` 周围的，和别处 `/forceload` 的。
    pub(crate) fn route(&self, centers: &[IVec3], radius: i32) -> Route {
        Route::new(centers, radius, self.lv.forceloads.iter().copied())
    }

    fn air(&self, p: IVec3) -> bool {
        self.get(p) == AIR && self.height.contains(p.y)
    }

    /// `centers` 周围的区块里每个区段随机挑 3 格。`Level::tick_all` 每刻调；`pub` 只为基准程序（bench_hooks）单独量它。
    pub fn random_ticks(&mut self, centers: &[IVec3], radius: i32) {
        // 规则 `random_tick_speed`：每个区段每刻挑几格
        let speed = self.lv.game_rules.get(Rule::RANDOM_TICK_SPEED);
        let world = self.world;
        let growth = Growth { world, height: self.height, speed, dark: self.lv.sky_darken(), vines: self.lv.game_rules.on(Rule::SPREAD_VINES) };
        let look = |(x, z)| {
            let cells = world.growing_cells(x, z);
            (cells.map_or_else(|| world.growing(x, z), |g| g.mask) != 0).then_some(cells)
        };
        self.sweep(&self.route(centers, radius), look, |k, cells, dice, deep| growth.idle(k, cells, dice, deep), |e, k, cells| e.tick_column(k, cells, speed));
    }

    /// 一列里每段挑 `speed` 格。
    fn tick_column(&mut self, (x, z): (i32, i32), cells: Option<&Growing>, speed: i32) {
        let world = self.world;
        let mask = cells.map_or_else(|| world.growing(x, z), |g| g.mask);
        if !world.loaded(x, z) {
            return;
        }
        let mut cells = cells.map(|g| g.sections());
        for i in 0..self.height.sections() {
            if mask >> i & 1 == 0 {
                continue;
            }
            let cells = cells.as_mut().and_then(|c| c.next()).map(|(_, c)| c);
            let sy = self.height.section_y(i);
            for _ in 0..speed {
                let r = self.lv.random();
                let at = picked(r);
                let p = IVec3::new(x * 16 + at[0] as i32, sy * 16 + at[1] as i32, z * 16 + at[2] as i32);
                // 绝大多数挑到的不会变，看一位就跳过；这一刻里刚改过的那份位图还不知道
                if cells.is_some_and(|c| !world::growing::has(c, world::idx(at[0], at[1], at[2])) && self.edited(p).is_none()) {
                    continue;
                }
                let id = self.get(p);
                if reg().state(id).flag(flag::RANDOM_TICK) {
                    self.random_tick(p, id);
                }
            }
        }
    }

    pub fn random_tick(&mut self, p: IVec3, id: BlockId) {
        let r = reg();
        let b = r.block(id);
        if b.class.starts_with("Weathering") {
            return self.weather(p, id);
        }
        let up = p + vec(UP);
        if crate::behavior::overridden(id, crate::behavior::over::RANDOM_TICK) {
            return self.mod_random_tick(p, id);
        }
        match kind(id) {
            Kind::Mod => self.mod_random_tick(p, id),
            Kind::Crop => {
                // 甜菜和火把花有三分之一的机会不长
                if matches!(b.name, "beetroots" | "torchflower_crop") && self.int(3) == 0 {
                    return;
                }
                if self.raw_light(p) >= 9 && num(id, "age") < max_age(id) {
                    let n = (25.0 / self.growth_speed(p, id)) as i32 + 1;
                    if self.int(n) == 0 {
                        self.grow_crop(p, id, 1);
                    }
                }
            }
            Kind::IeHemp => self.hemp_tick(p, id),
            Kind::Pitcher => {
                if r.is(id, "half", "lower") {
                    let n = (25.0 / self.growth_speed(p, id)) as i32 + 1;
                    if self.int(n) == 0 {
                        self.grow_pitcher(p, id);
                    }
                }
            }
            Kind::Stem => {
                if self.raw_light(p) < 9 {
                    return;
                }
                let n = (25.0 / self.growth_speed(p, id)) as i32 + 1;
                if self.int(n) == 0 {
                    self.grow_stem(p, id);
                }
            }
            Kind::Cane => {
                if self.air(up) {
                    let mut h = 1;
                    while r.same_block(self.get(p - IVec3::Y * h), id) {
                        h += 1;
                    }
                    if h < 3 {
                        if num(id, "age") == 15 {
                            self.set(up, b.base);
                            self.set(p, with(id, "age", "0"));
                        } else {
                            self.set(p, set_num(id, "age", num(id, "age") + 1));
                        }
                    }
                }
            }
            Kind::Cactus => {
                if !self.air(up) {
                    return;
                }
                let age = num(id, "age");
                let mut h = 1;
                while r.same_block(self.get(p - IVec3::Y * h), id) {
                    h += 1;
                    if h == 3 && age == 15 {
                        return;
                    }
                }
                if age == 8 && self.survives(b.base, up) {
                    if self.float() <= if h >= 3 { 0.25 } else { 0.1 } {
                        self.set(up, base("cactus_flower"));
                    }
                } else if age == 15 && h < 3 {
                    self.set(up, b.base);
                    self.set(p, with(id, "age", "0"));
                }
                if age < 15 && r.same_block(self.get(p), id) {
                    self.set(p, set_num(id, "age", age + 1));
                }
            }
            Kind::BambooSapling => {
                if self.int(3) == 0 && self.air(up) && self.raw_light(up) >= 9 {
                    self.set(up, with(base("bamboo"), "leaves", "small"));
                }
            }
            Kind::Bamboo => {
                if num(id, "stage") == 0 && self.int(3) == 0 && self.air(up) && self.raw_light(up) >= 9 {
                    let h = self.bamboo_below(p) + 1;
                    if h < 16 {
                        self.grow_bamboo(p, id, h);
                    }
                }
            }
            Kind::Kelp | Kind::CaveVines => {
                let d = if kind(id) == Kind::Kelp { UP } else { DOWN };
                let odds = if d == UP { KELP_ODDS } else { CAVE_VINES_ODDS };
                if num(id, "age") < 25 && self.float() < odds {
                    self.grow_head(p, id, d);
                }
            }
            Kind::Vine => self.spread_vine(p, id),
            Kind::Grass => {
                if !self.grass_lives(p) {
                    self.set(p, DIRT);
                } else if self.light(up) >= 9 {
                    for _ in 0..4 {
                        let q = p + IVec3::new(self.int(3) - 1, self.int(5) - 3, self.int(3) - 1);
                        if self.get(q) == DIRT && self.grass_lives(q) && !self.water_at(q + vec(UP)) {
                            let snowy = tag(self.get(q + vec(UP)), "snow");
                            self.set(q, withb(b.base, "snowy", snowy));
                        }
                    }
                }
            }
            Kind::Sapling => {
                if self.light(up) >= 9 && self.int(7) == 0 {
                    self.advance_tree(p, id);
                }
            }
            Kind::Propagule => {
                if on(id, "hanging") {
                    if num(id, "age") < 4 {
                        self.set(p, set_num(id, "age", num(id, "age") + 1));
                    }
                } else if self.int(7) == 0 {
                    self.advance_tree(p, id);
                }
            }
            Kind::Cocoa => {
                if num(id, "age") < 2 && self.int(5) == 0 {
                    self.set(p, set_num(id, "age", num(id, "age") + 1));
                }
            }
            Kind::Berry => {
                if num(id, "age") < 3 && self.int(5) == 0 && self.raw_light(up) >= 9 {
                    self.set(p, set_num(id, "age", num(id, "age") + 1));
                }
            }
            Kind::Branch => {
                if self.light(up) >= 9 && self.int(4) == 0 {
                    let hooks = self.lv.hooks.clone();
                    if let Some(t) = hooks.tree_rules() {
                        t.grow_more(self, p);
                    }
                }
            }
            Kind::Mushroom => self.spread_mushroom(p, id),
            Kind::Chorus => self.grow_chorus(p, id),
            Kind::Budding => {
                if self.int(5) != 0 {
                    return;
                }
                let d = self.int(6) as usize;
                let q = p + vec(d);
                let n = self.get(q);
                let next = match r.block(n).name {
                    "air" => "small_amethyst_bud",
                    "water" if r.state(n).fluid_amount() == 8 => "small_amethyst_bud",
                    "small_amethyst_bud" if facing_of(n) == d => "medium_amethyst_bud",
                    "medium_amethyst_bud" if facing_of(n) == d => "large_amethyst_bud",
                    "large_amethyst_bud" if facing_of(n) == d => "amethyst_cluster",
                    _ => return,
                };
                let wet = self.water_at(q);
                self.set(q, withb(face(base(next), d), "waterlogged", wet));
            }
            Kind::Eyeblossom | Kind::Pot => self.eyeblossom(p, id),
            Kind::Leaves => {
                let id = self.get(p);
                if kind(id) == Kind::Leaves && !on(id, "persistent") && num(id, "distance") == 7 {
                    for s in self.drops(p, id, None) {
                        self.pop(p, s);
                    }
                    let left = self.leftover(id);
                    self.set(p, left);
                }
            }
            Kind::Farmland => {
                self.fire::<crate::hooks::FarmlandRandomTick>(&mut crate::hooks::FarmlandRandomTick { pos: p, state: id });
                let wet = (-4..=4).any(|x| (-4..=4).any(|z| (0..=1).any(|y| self.water_at(p + IVec3::new(x, y, z))))) || self.raining_at(up);
                let m = num(id, "moisture");
                if wet {
                    if m < 7 {
                        self.set(p, with(id, "moisture", "7"));
                    }
                } else if m > 0 {
                    self.set(p, set_num(id, "moisture", m - 1));
                } else if !tag(self.get(up), "maintains_farmland") {
                    self.set(p, world::DIRT);
                }
            }
            Kind::Snow => {
                if self.world.light(p)[1] > 11 {
                    for s in self.drops(p, id, None) {
                        self.pop(p, s);
                    }
                    self.set(p, AIR);
                }
            }
            Kind::Ice => {
                if self.world.light(p)[1] as i32 > 11 - r.state(id).dampen as i32 {
                    self.set(p, base("water"));
                }
            }
            Kind::TurtleEgg => {
                // 没有海龟，孵到最后一步就停
                let night = self.lv.is_night();
                if (night && self.int(500) == 0 || self.lv.day > 21062.0 && self.lv.day < 21905.0) && num(id, "hatch") < 2 && tag(self.get(p + vec(DOWN)), "sand") {
                    self.lv.sound(p, "entity.turtle.egg_crack", 0.7, 1.0);
                    self.set(p, set_num(id, "hatch", num(id, "hatch") + 1));
                }
            }
            Kind::RedstoneOre => {
                if on(id, "lit") {
                    self.set(p, withb(id, "lit", false));
                }
            }
            Kind::Dripstone => self.drip(p, id),
            Kind::Liquid => self.lava_fire(p),
            _ => {}
        }
    }

    /// 计划刻里轮到的、不归红石管的方块。
    pub(crate) fn grow_tick(&mut self, p: IVec3, id: BlockId) {
        match kind(id) {
            Kind::Falling | Kind::ConcretePowder | Kind::Anvil => self.start_falling(p),
            Kind::Leaves => {
                let d = self.leaf_distance(p);
                if d != num(id, "distance") {
                    self.set(p, set_num(id, "distance", d));
                }
            }
            Kind::Fire => self.burn(p, id),
            Kind::Coral => {
                if !self.coral_wet(p, id) {
                    let dead = base(&format!("dead_{}", reg().block(id).name));
                    self.set(p, reg().copy_props(id, dead));
                }
            }
            Kind::Composter => {
                if num(id, "level") == 7 {
                    self.set(p, with(id, "level", "8"));
                    self.lv.sound(p, "block.composter.ready", 1.0, 1.0);
                }
            }
            Kind::Eyeblossom => self.eyeblossom(p, id),
            Kind::Cauldron => {
                // 滴水石锥滴下来的
                let Some(lava) = self.drip_into(p) else { return };
                let s = match (reg().block(id).name, lava) {
                    ("cauldron", true) => base("lava_cauldron"),
                    ("cauldron", false) => with(base("water_cauldron"), "level", "1"),
                    ("water_cauldron", false) if num(id, "level") < 3 => set_num(id, "level", num(id, "level") + 1),
                    _ => return,
                };
                self.set(p, s);
                self.lv.sound(p, if lava { "block.pointed_dripstone.drip_lava_into_cauldron" } else { "block.pointed_dripstone.drip_water_into_cauldron" }, 1.0, 1.0);
            }
            _ => {}
        }
    }

    // ---------------- 作物 ----------------

    /// CropBlock.getGrowthSpeed。
    pub fn growth_speed(&self, p: IVec3, id: BlockId) -> f32 {
        let mut v = 1.0;
        let below = p + vec(DOWN);
        for x in -1..=1 {
            for z in -1..=1 {
                let n = self.get(below + IVec3::new(x, 0, z));
                let mut s: f32 = if kind(n) == Kind::Farmland { if num(n, "moisture") > 0 { 3.0 } else { 1.0 } } else { 0.0 };
                if x != 0 || z != 0 {
                    s /= 4.0;
                }
                v += s;
            }
        }
        let same = |d: IVec3| reg().same_block(self.get(p + d), id);
        let ew = same(vec(W)) || same(vec(E));
        let ns = same(vec(N)) || same(vec(S));
        if ew && ns || [N, S].iter().any(|&a| [E, W].iter().any(|&b| same(vec(a) + vec(b)))) {
            v /= 2.0;
        }
        v
    }

    fn grow_crop(&mut self, p: IVec3, id: BlockId, n: u32) {
        let max = max_age(id);
        let age = (num(id, "age") + n).min(max);
        let new = if reg().block(id).name == "torchflower_crop" && age == 2 { base("torchflower") } else { set_num(id, "age", age) };
        self.set(p, new);
    }

    /// HempBlock.canGrowTop：下半截、上面是空气。
    fn hemp_can_top(&self, p: IVec3, id: BlockId) -> bool {
        reg().is(id, "half", "lower") && self.get(p + vec(UP)) == AIR
    }

    /// HempBlock.randomTick：只有下半截随机刻；没长满就长一龄，长满了冒上半截。
    fn hemp_tick(&mut self, p: IVec3, id: BlockId) {
        if !reg().is(id, "half", "lower") || self.raw_light(p) < 9 {
            return;
        }
        let young = num(id, "age") < 4;
        let top = self.hemp_can_top(p, id);
        if !(young || top) {
            return;
        }
        let n = (25.0 / self.growth_speed(p, id)) as i32 + 1;
        if self.int(n) != 0 {
            return;
        }
        if young {
            self.set(p, set_num(id, "age", num(id, "age") + 1));
        } else {
            self.set(p + vec(UP), with(set_num(id, "age", 4), "half", "upper"));
        }
    }

    /// HempBlock.isValidBonemealTarget / growCrops：超过 4 龄的部分变成上半截。
    fn hemp_meal(&mut self, p: IVec3, id: BlockId) -> bool {
        let lower = reg().is(id, "half", "lower");
        if !(num(id, "age") < 4 && lower || self.hemp_can_top(p, id)) {
            return false;
        }
        let age = num(id, "age") + 2 + self.int(4) as u32;
        let top = age > 4 && self.hemp_can_top(p, id);
        self.set(p, with(set_num(id, "age", age.min(4)), "half", "lower"));
        if top {
            self.set(p + vec(UP), with(set_num(id, "age", 4), "half", "upper"));
        }
        true
    }

    fn grow_pitcher(&mut self, p: IVec3, id: BlockId) -> bool {
        let age = num(id, "age");
        let up = self.get(p + vec(UP));
        if age >= 4 || self.raw_light(p) < 8 || age + 1 >= 3 && !(up == AIR || reg().same_block(up, id)) {
            return false;
        }
        let s = set_num(id, "age", age + 1);
        self.put(p, s);
        if age + 1 >= 3 {
            self.put(p + vec(UP), with(s, "half", "upper"));
        }
        true
    }

    fn grow_stem(&mut self, p: IVec3, id: BlockId) {
        let age = num(id, "age");
        if age < 7 {
            self.set(p, set_num(id, "age", age + 1));
            return;
        }
        let d = HORIZONTAL[self.int(4) as usize];
        let q = p + vec(d);
        let melon = reg().block(id).name.starts_with("melon");
        if self.air(q) && tag(self.get(q + vec(DOWN)), "supports_stem_fruit") {
            self.set(q, base(if melon { "melon" } else { "pumpkin" }));
            self.set(p, face(base(if melon { "attached_melon_stem" } else { "attached_pumpkin_stem" }), d));
        }
    }

    fn bamboo_below(&self, p: IVec3) -> i32 {
        (1..=16).take_while(|&h| named(self.get(p - IVec3::Y * h), "bamboo")).count() as i32
    }

    fn grow_bamboo(&mut self, p: IVec3, id: BlockId, h: i32) {
        let bamboo = |q: BlockId| named(q, "bamboo");
        let (b1, b2) = (self.get(p - IVec3::Y), self.get(p - IVec3::Y * 2));
        let mut leaves = "none";
        if h >= 1 {
            if !bamboo(b1) || reg().is(b1, "leaves", "none") {
                leaves = "small";
            } else {
                leaves = "large";
                if bamboo(b2) {
                    self.set(p - IVec3::Y, with(b1, "leaves", "small"));
                    self.set(p - IVec3::Y * 2, with(b2, "leaves", "none"));
                }
            }
        }
        let age = if num(id, "age") != 1 && !bamboo(b2) { "0" } else { "1" };
        let stage = if (h < 11 || self.float() >= 0.25) && h != 15 { "0" } else { "1" };
        self.set(p + vec(UP), with(with(with(base("bamboo"), "age", age), "leaves", leaves), "stage", stage));
    }

    /// 海带、洞穴藤蔓的头往前长一格。
    fn grow_head(&mut self, p: IVec3, id: BlockId, d: usize) -> bool {
        let q = p + vec(d);
        let n = self.get(q);
        let kelp = kind(id) == Kind::Kelp;
        if !self.height.contains(q.y) ||!(if kelp { kind(n) == Kind::Liquid && self.water_at(q) } else { n == AIR }) {
            return false;
        }
        let mut s = set_num(id, "age", (num(id, "age") + 1).min(25));
        if !kelp {
            s = withb(s, "berries", self.float() < 0.11);
        }
        self.set(q, s);
        true
    }

    fn spread_vine(&mut self, p: IVec3, id: BlockId) {
        if !self.lv.game_rules.on(Rule::SPREAD_VINES) || self.int(4) != 0 {
            return;
        }
        let d = self.int(6) as usize;
        let vine = base("vine");
        let has = |d: usize| on(id, DIR_NAMES[d]);
        let ok = |e: &Self, q: IVec3, d: usize| e.attach(q, d);
        // 附近 9×3×9 里不能超过 5 个
        let crowded = |e: &Self| {
            let mut n = 5;
            for x in -4..=4 {
                for z in -4..=4 {
                    for y in -1..=1 {
                        if named(e.get(p + IVec3::new(x, y, z)), "vine") {
                            n -= 1;
                            if n <= 0 {
                                return true;
                            }
                        }
                    }
                }
            }
            false
        };
        if d / 2 != 1 && !has(d) {
            if crowded(self) {
                return;
            }
            let q = p + vec(d);
            if self.get(q) != AIR {
                if ok(self, p, d) {
                    self.set(p, withb(id, DIR_NAMES[d], true));
                }
                return;
            }
            let (a, b) = (cw(d), ccw(d));
            let (qa, qb) = (q + vec(a), q + vec(b));
            if has(a) && ok(self, q, a) {
                self.set(q, withb(vine, DIR_NAMES[a], true));
            } else if has(b) && ok(self, q, b) {
                self.set(q, withb(vine, DIR_NAMES[b], true));
            } else if has(a) && self.air(qa) && ok(self, qa, opposite(d)) {
                self.set(qa, withb(vine, DIR_NAMES[opposite(d)], true));
            } else if has(b) && self.air(qb) && ok(self, qb, opposite(d)) {
                self.set(qb, withb(vine, DIR_NAMES[opposite(d)], true));
            } else if self.float() < 0.05 && ok(self, q, UP) {
                self.set(q, withb(vine, "up", true));
            }
            return;
        }
        if d == UP && p.y < self.height.max_y() {
            if ok(self, p, UP) {
                self.set(p, withb(id, "up", true));
                return;
            }
            let up = p + vec(UP);
            if self.air(up) {
                if crowded(self) {
                    return;
                }
                let mut s = id;
                for h in HORIZONTAL {
                    if self.int(2) == 0 || !ok(self, up, h) {
                        s = withb(s, DIR_NAMES[h], false);
                    }
                }
                if HORIZONTAL.iter().any(|&h| on(s, DIR_NAMES[h])) {
                    self.set(up, withb(s, "up", false));
                }
                return;
            }
        }
        let q = p + vec(DOWN);
        let n = self.get(q);
        if q.y >= self.height.min_y() && (n == AIR || named(n, "vine")) {
            let was = if n == AIR { vine } else { n };
            let mut s = was;
            for h in HORIZONTAL {
                if self.int(2) == 0 && has(h) {
                    s = withb(s, DIR_NAMES[h], true);
                }
            }
            if s != was && HORIZONTAL.iter().any(|&h| on(s, DIR_NAMES[h])) {
                self.set(q, s);
            }
        }
    }

    fn grass_lives(&self, p: IVec3) -> bool {
        grass_lives(&|q| self.get(q), p)
    }

    fn spread_mushroom(&mut self, p: IVec3, id: BlockId) {
        if self.int(25) != 0 {
            return;
        }
        let mut n = 5;
        for x in -4..=4 {
            for z in -4..=4 {
                for y in -1..=1 {
                    n -= reg().same_block(self.get(p + IVec3::new(x, y, z)), id) as i32;
                }
            }
        }
        if n <= 0 {
            return;
        }
        let mut c = p;
        let step = |e: &mut Self, c: IVec3| c + IVec3::new(e.int(3) - 1, e.int(2) - e.int(2), e.int(3) - 1);
        let mut q = step(self, c);
        for _ in 0..4 {
            if self.air(q) && self.mushroom_ok(q, id) {
                c = q;
            }
            q = step(self, c);
        }
        if self.air(q) && self.mushroom_ok(q, id) {
            self.set(q, id);
        }
    }

    /// 蘑菇还要求够暗（菌丝、灰化土上不用）。
    fn mushroom_ok(&self, p: IVec3, id: BlockId) -> bool {
        self.survives(id, p) && (tag(self.get(p + vec(DOWN)), "overrides_mushroom_light_requirement") || self.raw_light(p) < 13)
    }

    fn grow_chorus(&mut self, p: IVec3, id: BlockId) {
        let up = p + vec(UP);
        let age = num(id, "age");
        if !self.air(up) || age >= 5 {
            return;
        }
        let plant = |e: &Self, q: IVec3| named(e.get(q), "chorus_plant");
        let ground = |e: &Self, q: IVec3| tag(e.get(q), "supports_chorus_flower");
        let clear = |e: &Self, q: IVec3, skip: usize| HORIZONTAL.iter().all(|&d| d == skip || e.get(q + vec(d)) == AIR);
        let below = p + vec(DOWN);
        let (mut tall, mut rooted) = (false, false);
        if ground(self, below) {
            tall = true;
        } else if plant(self, below) {
            let mut h = 1;
            for _ in 0..4 {
                let q = p - IVec3::Y * (h + 1);
                if !plant(self, q) {
                    rooted = ground(self, q);
                    break;
                }
                h += 1;
            }
            tall = h < 2 || h <= self.int(if rooted { 5 } else { 4 });
        } else if self.get(below) == AIR {
            tall = true;
        }
        let stalk = |e: &Self| {
            (0..6).fold(base("chorus_plant"), |s, d| {
                let n = e.get(p + vec(d));
                withb(s, DIR_NAMES[d], named(n, "chorus_plant") || named(n, "chorus_flower") || d == DOWN && tag(n, "supports_chorus_plant"))
            })
        };
        let flower = |a: u32| set_num(base("chorus_flower"), "age", a);
        if tall && clear(self, up, 9) && self.air(p + IVec3::Y * 2) {
            let s = stalk(self);
            self.put(p, withb(s, "up", true));
            self.set(up, flower(age));
            self.lv.sound(up, "block.chorus_flower.grow", 1.0, 1.0);
        } else if age < 4 {
            let n = self.int(4) + rooted as i32;
            let mut grew = false;
            for _ in 0..n {
                let d = HORIZONTAL[self.int(4) as usize];
                let q = p + vec(d);
                if self.air(q) && self.air(q + vec(DOWN)) && clear(self, q, opposite(d)) {
                    let s = stalk(self);
                    self.put(p, withb(s, DIR_NAMES[d], true));
                    self.set(q, flower(age + 1));
                    self.lv.sound(q, "block.chorus_flower.grow", 1.0, 1.0);
                    grew = true;
                }
            }
            if !grew {
                self.set(p, flower(5));
                self.lv.sound(p, "block.chorus_flower.death", 1.0, 1.0);
            }
        } else {
            self.set(p, flower(5));
            self.lv.sound(p, "block.chorus_flower.death", 1.0, 1.0);
        }
    }

    /// 眼眸花：晚上开、白天合，附近的跟着一起变。
    fn eyeblossom(&mut self, p: IVec3, id: BlockId) {
        let n = reg().block(id).name;
        let open = n.contains("open_eyeblossom");
        if !n.contains("eyeblossom") || open == (self.lv.day > 12600.0 && self.lv.day < 23401.0) {
            return;
        }
        let new = base(&if open { n.replace("open_", "closed_") } else { n.replace("closed_", "open_") });
        self.set(p, new);
        self.lv.sound(p, if open { "block.eyeblossom.close_long" } else { "block.eyeblossom.open_long" }, 1.0, 1.0);
        for x in -3..=3 {
            for y in -2..=2 {
                for z in -3..=3 {
                    let q = p + IVec3::new(x, y, z);
                    if self.get(q) == id && kind(id) == Kind::Eyeblossom {
                        let dist = ((x * x + y * y + z * z) as f64).sqrt();
                        let t = (dist * 5.0) as i32 + self.int((dist * 5.0) as i32 + 1);
                        self.lv.schedule(q, t.max(1) as u64, 0, false);
                    }
                }
            }
        }
    }

    // ---------------- 树、树叶 ----------------

    pub(crate) fn leaf_distance(&self, p: IVec3) -> u32 {
        (0..6)
            .map(|d| {
                let n = self.get(p + vec(d));
                if tag(n, "prevents_nearby_leaf_decay") {
                    1
                } else if kind(n) == Kind::Leaves {
                    num(n, "distance") + 1
                } else {
                    7
                }
            })
            .min()
            .unwrap_or(7)
            .min(7)
    }

    fn advance_tree(&mut self, p: IVec3, id: BlockId) {
        if num(id, "stage") == 0 {
            self.set(p, with(id, "stage", "1"));
        } else {
            self.grow_tree(p);
        }
    }

    // ---------------- 铜生锈 ----------------

    fn weather(&mut self, p: IVec3, id: BlockId) {
        if self.float() >= 0.056_888_89 {
            return;
        }
        let age = |id: BlockId| {
            let b = reg().block(id);
            b.class.starts_with("Weathering").then(|| ["exposed_", "weathered_", "oxidized_"].iter().position(|s| b.name.contains(s)).map_or(0, |i| i + 1))
        };
        let Some(mine) = age(id) else { return };
        let (mut same, mut older) = (0, 0);
        for x in -4i32..=4 {
            for y in -4i32..=4 {
                for z in -4i32..=4 {
                    let l = x.abs() + y.abs() + z.abs();
                    if l == 0 || l > 4 {
                        continue;
                    }
                    match age(self.get(p + IVec3::new(x, y, z))) {
                        Some(a) if a < mine => return,
                        Some(a) if a > mine => older += 1,
                        Some(_) => same += 1,
                        None => {}
                    }
                }
            }
        }
        let c = (older + 1) as f32 / (older + same + 1) as f32;
        if self.float() < c * c * if mine == 0 { 0.75 } else { 1.0 }
            && let Some(n) = rules().rust(reg().block(id).name)
        {
            self.swap_block(p, id, base(n));
        }
    }

    /// 换成另一种方块但保留状态；门、双箱子两半一起换。
    pub(crate) fn swap_block(&mut self, p: IVec3, id: BlockId, to: BlockId) {
        let new = reg().copy_props(id, to);
        let other = match kind(id) {
            Kind::Door => Some(p + vec(if reg().is(id, "half", "lower") { UP } else { DOWN })),
            Kind::Chest => Self::chest_dir(id).map(|d| p + vec(d)),
            _ => None,
        };
        // 箱子里的东西留着
        let keep = self.lv.entities.remove(&p);
        if let Some(q) = other.filter(|&q| reg().same_block(self.get(q), id)) {
            let k = self.lv.entities.remove(&q);
            let n = reg().copy_props(self.get(q), to);
            self.put(q, n);
            if let Some(k) = k {
                self.lv.entities.insert(q, k);
            }
        }
        self.set(p, new);
        if let Some(k) = keep {
            self.lv.entities.insert(p, k);
        }
    }

    // ---------------- 火 ----------------

    fn burns(&self, p: IVec3) -> bool {
        fire_odds(self.get(p)).0 > 0
    }

    pub(crate) fn fire_ok(&self, p: IVec3) -> bool {
        self.soul_fire(p).is_some() || self.sturdy(p + vec(DOWN), UP, Support::Full) || (0..6).any(|d| self.burns(p + vec(d)))
    }

    fn soul_fire(&self, p: IVec3) -> Option<BlockId> {
        tag(self.get(p + vec(DOWN)), "soul_fire_base_blocks").then(|| reg().default_of("soul_fire")).flatten()
    }

    pub(crate) fn fire_state(&self, p: IVec3, age: u32) -> BlockId {
        if let Some(soul) = self.soul_fire(p) {
            return soul;
        }
        let f = base("fire");
        let below = p + vec(DOWN);
        let s = if self.burns(below) || self.sturdy(below, UP, Support::Full) {
            f
        } else {
            (0..6).filter(|&d| d != DOWN).fold(f, |s, d| withb(s, DIR_NAMES[d], self.burns(p + vec(d))))
        };
        set_num(s, "age", age)
    }

    fn ignite_odds(&self, p: IVec3) -> i32 {
        if !self.air(p) { 0 } else { (0..6).map(|d| fire_odds(self.get(p + vec(d))).0).max().unwrap_or(0) as i32 }
    }

    fn burn(&mut self, p: IVec3, id: BlockId) {
        let t = 30 + self.int(10) as u64;
        self.lv.schedule(p, t, 0, false);
        // 规则 `fire_spread_radius_around_player`：附近没有玩家时火不变、不灭、不蔓延
        if !self.lv.fire_spreads_at(p) {
            return;
        }
        if !self.fire_ok(p) {
            self.set(p, AIR);
            return;
        }
        let below = p + vec(DOWN);
        let forever = tag(self.get(below), "infiniburn_overworld");
        let age = num(id, "age");
        if !forever && self.near_rain(p) && self.float() < 0.2 + age as f32 * 0.03 {
            self.set(p, AIR);
            return;
        }
        let new = (age + self.int(3) as u32 / 2).min(15);
        if new != age {
            self.put(p, set_num(id, "age", new));
        }
        if !forever {
            if !(0..6).any(|d| self.burns(p + vec(d))) {
                if !self.sturdy(below, UP, Support::Full) || age > 3 {
                    self.set(p, AIR);
                }
                return;
            }
            if age == 15 && self.int(4) == 0 && !self.burns(below) {
                self.set(p, AIR);
                return;
            }
        }
        for (d, chance) in [(E, 300), (W, 300), (DOWN, 250), (UP, 250), (N, 300), (S, 300)] {
            let q = p + vec(d);
            let n = self.get(q);
            if self.int(chance) < fire_odds(n).1 as i32 {
                if kind(n) == Kind::Tnt {
                    self.set(q, AIR);
                    self.prime(q, n, 80);
                    continue;
                }
                if self.int(age as i32 + 10) < 5 && !self.raining_at(q) {
                    let a = (age + self.int(5) as u32 / 4).min(15);
                    let s = self.fire_state(q, a);
                    self.set(q, s);
                } else {
                    self.set(q, AIR);
                }
            }
        }
        for x in -1..=1 {
            for z in -1..=1 {
                for y in -1..=4 {
                    if (x, y, z) == (0, 0, 0) {
                        continue;
                    }
                    let q = p + IVec3::new(x, y, z);
                    let odds = self.ignite_odds(q);
                    if odds > 0 {
                        let rate = 100 + (y - 1).max(0) * 100;
                        let o = (odds + 40 + 14) / (age as i32 + 30);
                        if o > 0 && self.int(rate) <= o && !self.near_rain(q) {
                            let a = (age + self.int(5) as u32 / 4).min(15);
                            let s = self.fire_state(q, a);
                            self.set(q, s);
                        }
                    }
                }
            }
        }
    }

    /// 打火石点这一格：空地放火；蜡烛、营火、TNT 点着。
    pub(crate) fn ignite(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        match kind(id) {
            Kind::Campfire | Kind::Candle | Kind::CandleCake if !on(id, "lit") && !on(id, "waterlogged") => {
                self.set(p, withb(id, "lit", true));
                true
            }
            // TntBlock.useItemOn：点着了才拿掉方块、才算用了打火石
            Kind::Tnt => {
                let lit = self.prime_by(p, id, 80, self.by);
                if lit {
                    self.set(p, AIR);
                }
                lit
            }
            _ if id == AIR && self.fire_ok(p) => {
                let s = self.fire_state(p, 0);
                self.set(p, s);
                true
            }
            _ => false,
        }
    }

    /// LavaFluid.randomTick：岩浆点着附近能烧的。
    fn lava_fire(&mut self, p: IVec3) {
        if !self.lv.fire_spreads_at(p) {
            return;
        }
        let hot = |e: &Self, q: IVec3| reg().state(e.get(q)).flag(flag::LAVA_IGNITES);
        let n = self.int(3);
        if n > 0 {
            let mut q = p;
            for _ in 0..n {
                q += IVec3::new(self.int(3) - 1, 1, self.int(3) - 1);
                let id = self.get(q);
                if id == AIR {
                    if (0..6).any(|d| hot(self, q + vec(d))) {
                        let s = self.fire_state(q, 0);
                        self.set(q, s);
                        return;
                    }
                } else if reg().state(id).flag(flag::BLOCKS_MOTION) {
                    return;
                }
            }
        } else {
            for _ in 0..3 {
                let q = p + IVec3::new(self.int(3) - 1, 0, self.int(3) - 1);
                if self.air(q + vec(UP)) && hot(self, q) {
                    let s = self.fire_state(q + vec(UP), 0);
                    self.set(q + vec(UP), s);
                }
            }
        }
    }

    // ---------------- 滴水石锥 ----------------

    fn spike(&self, p: IVec3) -> Option<usize> {
        let id = self.get(p);
        (kind(id) == Kind::Dripstone).then(|| dir_named(reg().get(id, "vertical_direction").unwrap_or("up")))
    }

    fn drip(&mut self, p: IVec3, id: BlockId) {
        let roll = self.float();
        let grow = self.float() < 0.011_377_778;
        if self.spike(p) != Some(DOWN) || self.spike(p + vec(UP)) == Some(DOWN) {
            return;
        }
        // 石锥根部上面那块、再上面的流体
        let root = p + vec(UP);
        let src = root + vec(UP);
        let source = |id: BlockId| reg().state(id).fluid & world::blocks::fluid::SOURCE != 0;
        let mut tip = p;
        while self.spike(tip + vec(DOWN)) == Some(DOWN) && p.y - tip.y < 11 {
            tip += vec(DOWN);
        }
        let top = self.get(src);
        if source(top) || named(self.get(root), "mud") {
            let lava = reg().state(top).lava();
            if roll < if lava { 0.058_593_75 } else { 0.175_781_25 } {
                if named(self.get(root), "mud") {
                    self.set(root, base("clay"));
                } else {
                    let q = (1..=11).map(|k| tip - IVec3::Y * k).take_while(|&q| self.get(q) == AIR || kind(self.get(q)) == Kind::Cauldron).find(|&q| self.get(q) != AIR);
                    if let Some(q) = q {
                        self.lv.schedule(q, 50 + (tip.y - q.y) as u64, 0, false);
                    }
                }
            }
        }
        if !grow || !named(self.get(root), "dripstone_block") || !named(top, "water") || !source(top) || p.y - tip.y >= 7 {
            return;
        }
        if self.int(2) == 0 {
            self.grow_spike(tip, DOWN, id);
        } else {
            // 下面 10 格内长石笋
            for k in 1..=10 {
                let q = tip - IVec3::Y * k;
                let n = self.get(q);
                if self.spike(q) == Some(UP) {
                    self.grow_spike(q, UP, id);
                    return;
                }
                if n != AIR {
                    if self.sturdy(q, UP, Support::Full) && k > 1 {
                        self.grow_spike(q, UP, id);
                    }
                    return;
                }
            }
        }
    }

    fn grow_spike(&mut self, from: IVec3, d: usize, id: BlockId) {
        let q = from + vec(d);
        let n = self.get(q);
        let b = reg().block(id).base;
        let wet = self.water_at(q);
        if self.spike(q) == Some(opposite(d)) {
            self.set(from, with(self.get(from), "thickness", "tip_merge"));
            self.set(q, with(n, "thickness", "tip_merge"));
        } else if n == AIR || named(n, "water") {
            let s = withb(with(with(b, "vertical_direction", DIR_NAMES[d]), "thickness", "tip"), "waterlogged", wet);
            self.set(q, s);
        }
    }

    /// 正上方有没有在滴的石锥：Some(滴的是岩浆)。
    pub(crate) fn drip_into(&self, p: IVec3) -> Option<bool> {
        let tip = (1..=11).map(|k| p + IVec3::Y * k).find(|&q| self.get(q) != AIR)?;
        self.spike(tip)?;
        let root = (0..12).map(|k| tip + IVec3::Y * k).find(|&q| self.spike(q).is_none())?;
        let s = reg().state(self.get(root + vec(UP)));
        (s.fluid & world::blocks::fluid::SOURCE != 0).then(|| s.lava())
    }

    // ---------------- 骨粉 ----------------

    /// BonemealableBlock.findSpreadableNeighbourPos：旁边能种下同样东西的空地。
    fn near_spot(&mut self, p: IVec3, id: BlockId) -> Option<IVec3> {
        let k = self.int(4) as usize;
        (0..4).map(|i| p + vec(HORIZONTAL[(i + k) % 4])).find(|&q| self.air(q) && self.survives(id, q))
    }

    /// 用成了的绿点和声音（`LevelEvent.PARTICLES_AND_SOUND_PLANT_GROWTH`）。
    pub(crate) fn boosted(&mut self, p: IVec3) {
        self.lv.puff("happy", p.as_dvec3() + 0.5, glam::DVec3::splat(0.5), 15);
        self.lv.sound(p, "item.bone_meal.use", 1.0, 1.0);
    }

    /// 对着 `p` 用骨粉，返回用掉没有。`f` = 点的那一面（水里长珊瑚扇、海草用）。
    pub fn bone_meal(&mut self, p: IVec3, f: usize) -> bool {
        let mut ev = crate::hooks::BonemealEvent::new(p, self.get(p));
        self.fire::<crate::hooks::BonemealEvent>(&mut ev);
        if ev.cancel {
            if ev.is_successful() {
                self.boosted(p);
            }
            return ev.is_successful();
        }
        let ok = self.bone_meal_on(p);
        if ok {
            self.boosted(p);
            return true;
        }
        let q = p + vec(f);
        if self.sturdy(p, f, Support::Full) && named(self.get(q), "water") && reg().state(self.get(q)).fluid_amount() == 8 {
            let grass = base("seagrass");
            for j in 0..128 {
                let mut t = q;
                let mut blocked = false;
                for _ in 0..j / 16 {
                    t += IVec3::new(self.int(3) - 1, (self.int(3) - 1) * self.int(3) / 2, self.int(3) - 1);
                    if reg().state(self.get(t)).flag(flag::COLLISION_FULL) {
                        blocked = true;
                        break;
                    }
                }
                if !blocked && named(self.get(t), "water") && reg().state(self.get(t)).fluid_amount() == 8 && self.survives(grass, t) {
                    self.set(t, grass);
                }
            }
            self.lv.puff("happy", q.as_dvec3() + 0.5, glam::DVec3::splat(0.5), 15);
            return true;
        }
        false
    }

    pub(crate) fn bone_meal_on(&mut self, p: IVec3) -> bool {
        let r = reg();
        let id = self.get(p);
        let b = r.block(id);
        let up = p + vec(UP);
        match kind(id) {
            Kind::Mod => {
                let Some(b) = crate::behavior::of_state(id) else { return false };
                let ok = b.is_valid_bonemeal_target(&crate::behavior::BlockCtx { e: self }.view(), p, id);
                if ok {
                    b.perform_bonemeal(&mut crate::behavior::BlockCtx { e: self }, p, id);
                }
                ok
            }
            Kind::Crop => {
                if num(id, "age") >= max_age(id) {
                    return false;
                }
                let n = match b.name {
                    "beetroots" => (2 + self.int(4)) as u32 / 3,
                    "torchflower_crop" => 1,
                    _ => (2 + self.int(4)) as u32,
                };
                self.grow_crop(p, id, n);
                true
            }
            Kind::IeHemp => self.hemp_meal(p, id),
            Kind::Pitcher => {
                let q = if r.is(id, "half", "lower") { p } else { p + vec(DOWN) };
                let s = self.get(q);
                self.grow_pitcher(q, s)
            }
            Kind::Stem => {
                let age = num(id, "age");
                if age >= 7 {
                    return false;
                }
                let n = (age + 2 + self.int(4) as u32).min(7);
                self.set(p, set_num(id, "age", n));
                if n == 7 {
                    let s = self.get(p);
                    self.random_tick(p, s);
                }
                true
            }
            Kind::Branch => {
                let hooks = self.lv.hooks.clone();
                let Some(t) = hooks.tree_rules().filter(|_| world::branch::of(id).is_some_and(|b| b.young().is_some())) else { return false };
                if self.float() < 0.45 {
                    t.grow_more(self, p);
                }
                true
            }
            Kind::Sapling | Kind::Propagule => {
                if on(id, "hanging") {
                    if num(id, "age") >= 4 {
                        return false;
                    }
                    self.set(p, set_num(id, "age", num(id, "age") + 1));
                } else if !self.sapling_takes_bone_meal(p) {
                    return false;
                } else if self.float() < 0.45 {
                    self.advance_tree(p, id);
                }
                true
            }
            Kind::Cocoa if num(id, "age") < 2 => {
                self.set(p, set_num(id, "age", num(id, "age") + 1));
                true
            }
            Kind::Berry if num(id, "age") < 3 => {
                self.set(p, set_num(id, "age", num(id, "age") + 1));
                true
            }
            Kind::Mushroom => {
                if self.float() < 0.4 {
                    self.grow_mushroom(p);
                }
                true
            }
            Kind::BambooSapling => {
                if !self.air(up) {
                    return false;
                }
                self.set(up, with(base("bamboo"), "leaves", "small"));
                true
            }
            Kind::Bamboo => {
                let mut top = p;
                while named(self.get(top + vec(UP)), "bamboo") {
                    top += vec(UP);
                }
                let mut h = self.bamboo_below(top) + 1;
                if h >= 16 || num(self.get(top), "stage") == 1 || !self.air(top + vec(UP)) {
                    return false;
                }
                for _ in 0..1 + self.int(2) {
                    let s = self.get(top);
                    if h >= 16 || num(s, "stage") == 1 || !self.air(top + vec(UP)) {
                        break;
                    }
                    self.grow_bamboo(top, s, h);
                    top += vec(UP);
                    h += 1;
                }
                true
            }
            Kind::Kelp => self.grow_head(p, id, UP),
            Kind::CaveVines | Kind::CaveVinesBody => {
                if on(id, "berries") {
                    return false;
                }
                self.set(p, withb(id, "berries", true));
                true
            }
            Kind::Lichen => self.spread_lichen(p, id),
            Kind::BigDripleaf => {
                let n = self.get(up);
                if n != AIR && !named(n, "water") {
                    return false;
                }
                let wet = self.water_at(up);
                self.put(p, r.copy_props(id, base("big_dripleaf_stem")));
                self.set(up, withb(face(base("big_dripleaf"), facing_of(id)), "waterlogged", wet));
                true
            }
            Kind::Grass if b.name == "grass_block" => {
                if !self.air(up) {
                    return false;
                }
                self.grass_meal(up);
                true
            }
            _ => self.bone_meal_named(p, id, b.name),
        }
    }

    fn bone_meal_named(&mut self, p: IVec3, id: BlockId, name: &str) -> bool {
        let r = reg();
        let up = p + vec(UP);
        let double = |e: &mut Self, n: &str| {
            let ok = e.air(up);
            if ok {
                e.put(p, with(base(n), "half", "lower"));
                e.set(up, with(base(n), "half", "upper"));
            }
            ok
        };
        match name {
            "short_grass" => double(self, "tall_grass"),
            "fern" => double(self, "large_fern"),
            "short_dry_grass" => {
                self.set(p, base("tall_dry_grass"));
                true
            }
            "tall_dry_grass" | "bush" | "firefly_bush" | "red_shrub" => {
                let s = base(if name == "tall_dry_grass" { "short_dry_grass" } else { name });
                match self.near_spot(p, s) {
                    Some(q) => {
                        self.set(q, s);
                        true
                    }
                    None => false,
                }
            }
            "sunflower" | "lilac" | "rose_bush" | "peony" => {
                let i = r.item(name);
                if let Some(i) = i {
                    self.pop(p, crate::item::Stack::new(i, 1));
                }
                true
            }
            "pink_petals" | "wildflowers" => {
                let n = num(id, "flower_amount");
                if n < 4 {
                    self.set(p, set_num(id, "flower_amount", n + 1));
                } else if let Some(i) = r.item(name) {
                    self.pop(p, crate::item::Stack::new(i, 1));
                }
                true
            }
            "seagrass" => {
                let n = self.get(up);
                if !named(n, "water") || r.state(n).fluid_amount() != 8 {
                    return false;
                }
                self.put(p, with(base("tall_seagrass"), "half", "lower"));
                self.set(up, with(base("tall_seagrass"), "half", "upper"));
                true
            }
            "azalea" | "flowering_azalea" => {
                if !self.sapling_takes_bone_meal(p) {
                    return false;
                }
                if self.float() < 0.45 {
                    self.grow_tree(p);
                }
                true
            }
            "rooted_dirt" => {
                let q = p + vec(DOWN);
                if !self.air(q) {
                    return false;
                }
                self.set(q, base("hanging_roots"));
                true
            }
            "pale_hanging_moss" => {
                let mut q = p;
                while r.same_block(self.get(q), id) {
                    q += vec(DOWN);
                }
                if !self.air(q) {
                    return false;
                }
                self.set(q, withb(id, "tip", true));
                true
            }
            "shelf_mushroom" if num(id, "age") < 1 => {
                self.set(p, set_num(id, "age", 1));
                true
            }
            "small_dripleaf" => {
                let q = if r.is(id, "half", "lower") { p } else { p + vec(DOWN) };
                let f = facing_of(id);
                let free = |e: &Self, q: IVec3| {
                    let n = e.get(q);
                    n == AIR || named(n, "water") || named(n, "small_dripleaf")
                };
                let want = 2 + self.int(4);
                let h = (0..want).take_while(|&k| free(self, q + IVec3::Y * k)).count() as i32;
                for k in 0..h {
                    let c = q + IVec3::Y * k;
                    let wet = self.water_at(c);
                    let n = base(if k + 1 == h { "big_dripleaf" } else { "big_dripleaf_stem" });
                    self.put(c, withb(face(n, f), "waterlogged", wet));
                }
                true
            }
            "big_dripleaf_stem" => {
                let mut q = p;
                while named(self.get(q), "big_dripleaf_stem") {
                    q += vec(UP);
                }
                named(self.get(q), "big_dripleaf") && self.bone_meal_on(q)
            }
            "mangrove_leaves" => {
                let q = p + vec(DOWN);
                if !self.air(q) {
                    return false;
                }
                self.set(q, with(withb(base("mangrove_propagule"), "hanging", true), "age", "0"));
                true
            }
            "sea_pickle" => {
                if !on(id, "waterlogged") || !tag(self.get(p + vec(DOWN)), "coral_blocks") {
                    return false;
                }
                for x in -2i32..=2 {
                    let w = 2 - x.abs();
                    for z in -w..=w {
                        for y in -1..=0 {
                            let q = p + IVec3::new(x, y, z);
                            if q != p && self.int(6) == 0 && named(self.get(q), "water") && tag(self.get(q + vec(DOWN)), "coral_blocks") {
                                let n = 1 + self.int(4) as u32;
                                self.set(q, withb(set_num(base("sea_pickle"), "pickles", n), "waterlogged", true));
                            }
                        }
                    }
                }
                self.set(p, with(id, "pickles", "4"));
                true
            }
            "moss_block" | "pale_moss_block" => {
                if !self.air(up) {
                    return false;
                }
                self.moss_patch(p, name == "pale_moss_block");
                true
            }
            "pale_moss_carpet" => {
                let s = self.moss_state(withb(base("pale_moss_carpet"), "bottom", false), up, true);
                if !self.air(up) || HORIZONTAL.iter().all(|&d| r.is(s, DIR_NAMES[d], "none")) {
                    return false;
                }
                self.set(up, s);
                true
            }
            _ => false,
        }
    }

    fn grass_meal(&mut self, start: IVec3) {
        // 平原的花
        const FLOWERS: [&str; 8] = ["dandelion", "poppy", "azure_bluet", "oxeye_daisy", "cornflower", "red_tulip", "orange_tulip", "pink_tulip"];
        'next: for j in 0..128 {
            let mut q = start;
            for _ in 0..j / 16 {
                q += IVec3::new(self.int(3) - 1, (self.int(3) - 1) * self.int(3) / 2, self.int(3) - 1);
                if !named(self.get(q + vec(DOWN)), "grass_block") || reg().state(self.get(q)).flag(flag::COLLISION_FULL) {
                    continue 'next;
                }
            }
            let n = self.get(q);
            if named(n, "short_grass") && self.int(10) == 0 {
                self.bone_meal_on(q);
            } else if n == AIR {
                let s = if self.int(8) == 0 { base(FLOWERS[self.int(8) as usize]) } else { base("short_grass") };
                if self.survives(s, q) {
                    self.set(q, s);
                }
            }
        }
    }

    fn moss_patch(&mut self, p: IVec3, pale: bool) {
        let moss = base(if pale { "pale_moss_block" } else { "moss_block" });
        let (rx, rz) = (2 + self.int(2), 2 + self.int(2));
        for x in -rx..=rx {
            for z in -rz..=rz {
                let (ex, ez) = (x.abs() == rx, z.abs() == rz);
                if ex && ez || (ex || ez) && self.float() > 0.75 {
                    continue;
                }
                // 上下 5 格里找地面
                let mut q = p + IVec3::new(x, 1, z);
                for _ in 0..5 {
                    if self.air(q) {
                        break;
                    }
                    q += vec(UP);
                }
                for _ in 0..5 {
                    if !self.air(q + vec(DOWN)) {
                        break;
                    }
                    q += vec(DOWN);
                }
                let g = q + vec(DOWN);
                let n = self.get(g);
                if !self.air(q) || !tag(n, "moss_replaceable") && n != moss {
                    continue;
                }
                self.set(g, moss);
                if self.float() < 0.6 {
                    let s = if pale {
                        ["pale_moss_carpet", "short_grass", "pale_moss_carpet", "short_grass", "tall_grass"][self.int(5) as usize]
                    } else {
                        match self.int(96) {
                            0..4 => "flowering_azalea",
                            4..11 => "azalea",
                            11..36 => "moss_carpet",
                            36..86 => "short_grass",
                            _ => "tall_grass",
                        }
                    };
                    let b = base(s);
                    if s == "tall_grass" {
                        if self.air(q + vec(UP)) {
                            self.put(q, with(b, "half", "lower"));
                            self.set(q + vec(UP), with(b, "half", "upper"));
                        }
                    } else if self.survives(b, q) {
                        self.set(q, b);
                    }
                }
            }
        }
    }

    /// MultifaceSpreader：随便挑一面往旁边爬。
    fn spread_lichen(&mut self, p: IVec3, id: BlockId) -> bool {
        let empty = (0..6).fold(base("glow_lichen"), |s, k| withb(s, DIR_NAMES[k], false));
        let mut tries: Vec<(IVec3, usize)> = Vec::new();
        for f in (0..6).filter(|&f| on(id, DIR_NAMES[f])) {
            for d in (0..6).filter(|d| d / 2 != f / 2) {
                // 同一格的另一面、旁边同一面、绕过棱角
                tries.extend([(p, d), (p + vec(d), f), (p + vec(d) + vec(f), opposite(d))]);
            }
        }
        while !tries.is_empty() {
            let k = self.int(tries.len() as i32) as usize;
            let (q, f) = tries.swap_remove(k);
            let n = self.get(q);
            let same = named(n, "glow_lichen");
            if !(n == AIR || same || named(n, "water")) || same && on(n, DIR_NAMES[f]) || !self.attach(q, f) {
                continue;
            }
            let wet = self.water_at(q);
            self.set(q, withb(withb(if same { n } else { empty }, DIR_NAMES[f], true), "waterlogged", wet));
            return true;
        }
        false
    }
}

/// 这个区段里有没有会随机变化的方块（给 View::growing 用）。
pub fn grows(ids: &[BlockId]) -> bool {
    ids.iter().any(|&id| id != AIR && reg().state(id).flag(flag::RANDOM_TICK))
}
