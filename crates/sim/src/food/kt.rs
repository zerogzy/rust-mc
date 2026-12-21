//! 森罗酒馆（Kaleidoscope Tavern）：酒瓶、酒桶、压榨桶、龙头、喝酒的效果。照原模组的类写，后端按咱们的方式。
//!
//! 酒（BottleBlockItem）的酿造等级（BREW_LEVEL 组件，0..6）存在物品的 damage 里：酒没有耐久，等级不同也不叠在一起，和原版组件一样。
//! 方块实体：
//! - 酒（DrinkBlock）：items 4 格，一瓶一格（各带各的等级）。
//! - 酒桶（BarrelBlock，只有 3×3×3 底层正中那格有）：items 0..4 原料、4 产物；data = [液体量, 液体种类, 盖着(1) | 等级 << 1, 配方 + 1（醋 = 0xFFFF）]，
//!   total[0..2] = 还要多久升一级（i32，-1 = 不算）。
//! - 压榨桶：items 一格；data = [液体量, 液体种类]。
//! - 龙头：data = [状态（0 平时 / 1 接酒 / 2 空开）, 开了几刻, 滴的粒子（0 无 / 1 水 / 2 岩浆）]。

use super::{btag, matches, recipes};
use crate::item::{Slot, Stack};
use crate::level::{Kind, kind};
use crate::place::*;
use crate::player::Player;
use crate::uses::{Arg, Did, Hand};
use crate::vitals::Effect;
use glam::{DVec3, IVec3};
use std::collections::HashMap;
use std::sync::LazyLock;
use world::blocks::{DIR_NAMES, opposite, reg};
use world::{AIR, BlockId};

// ---------------- 液体 ----------------

/// 酒桶、压榨桶能装的液体（种类 = 序号 + 1）。
pub const FLUIDS: [&str; 8] = ["water", "lava", "grape_juice", "ice_grape_juice", "gold_grape_juice", "green_grape_juice", "sweet_berries_juice", "glow_berries_juice"];
/// 对应的桶。
const BUCKETS: [&str; 8] = ["water_bucket", "lava_bucket", "grape_bucket", "ice_grape_bucket", "gold_grape_bucket", "green_grape_bucket", "sweet_berries_bucket", "glow_berries_bucket"];

/// 配方里的液体名（minecraft:water、kaleidoscope_tavern:grape_juice）→ 种类。
fn fluid_of(id: &str) -> u16 {
    let n = id.rsplit(':').next().unwrap_or(id);
    FLUIDS.iter().position(|f| *f == n).map_or(0, |i| i as u16 + 1)
}

/// 装满的桶 → 种类。
pub fn bucket_fluid(item: &str) -> u16 {
    BUCKETS.iter().position(|b| *b == item).map_or(0, |i| i as u16 + 1)
}

/// FluidType 的倒出 / 装进声音（果汁是普通桶声）。
fn bucket_sound(t: u16, fill: bool) -> &'static str {
    match (t, fill) {
        (2, false) => "item.bucket.empty_lava",
        (2, true) => "item.bucket.fill_lava",
        (_, false) => "item.bucket.empty",
        (_, true) => "item.bucket.fill",
    }
}

/// 液面模型（kc/extra/kt_fluid<宽>_<液体>）。
pub fn fluid_model(t: u16, size: u8) -> Option<String> {
    FLUIDS.get((t as usize).checked_sub(1)?).map(|f| format!("kc/extra/kt_fluid{size}_{f}"))
}

// ---------------- 酒 ----------------

/// 是放得下的瓶子（BottleBlockItem：空瓶、各种酒、燃烧瓶），等级存在 damage 里。
pub fn is_bottle(id: BlockId) -> bool {
    reg().default_of(crate::item::name(id)).is_some_and(|b| matches!(kind(b), Kind::KtDrink) || is(b, "KtMolotovBlock") || reg().block(b).name == "empty_bottle")
}

/// BottleBlockItem.getBrewLevel。
pub fn brew_level(s: &Stack) -> u8 {
    if is_bottle(s.id) { s.damage.min(6) as u8 } else { 0 }
}

/// BottleBlockItem.getFilledStack。
pub fn filled(id: BlockId, level: u8) -> Stack {
    Stack { damage: level.min(6) as u16, ..Stack::new(id, 1) }
}

/// 酿造等级的说法（message.kaleidoscope_tavern.barrel.brew_level.N）。
pub fn level_key(level: u8) -> &'static str {
    const K: [&str; 7] = [
        "message.kaleidoscope_tavern.barrel.brew_level.0",
        "message.kaleidoscope_tavern.barrel.brew_level.1",
        "message.kaleidoscope_tavern.barrel.brew_level.2",
        "message.kaleidoscope_tavern.barrel.brew_level.3",
        "message.kaleidoscope_tavern.barrel.brew_level.4",
        "message.kaleidoscope_tavern.barrel.brew_level.5",
        "message.kaleidoscope_tavern.barrel.brew_level.6",
    ];
    K[level.min(6) as usize]
}

/// 一条喝下去的效果（DrinkEffectData.Entry）：效果名、秒、等级、概率。
#[derive(Clone, Debug)]
pub struct Entry {
    pub effect: String,
    pub seconds: i32,
    pub amp: u8,
    pub chance: f32,
}

/// 名字 → 每个酿造等级一组（tools\食物导出 写的 kt_drinks.json）。
static DRINKS: LazyLock<HashMap<String, Vec<Vec<Entry>>>> = LazyLock::new(|| {
    let j: serde_json::Value = serde_json::from_str(include_str!("../../data/kt_drinks.json")).expect("kt_drinks.json 坏了");
    j.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| {
            let lv = v
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    l.as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| Entry {
                            effect: e[0].as_str().unwrap_or("").into(),
                            seconds: e[1].as_i64().unwrap_or(0) as i32,
                            amp: e[2].as_u64().unwrap_or(0) as u8,
                            chance: e[3].as_f64().unwrap_or(1.0) as f32,
                        })
                        .collect()
                })
                .collect();
            (k.clone(), lv)
        })
        .collect()
});

/// 这一瓶喝下去的那组效果：酒按等级（DrinkBlockItem，0 级没有），鸡尾酒取第一组（CocktailBlockItem）。
pub fn drink_entries(s: &Stack) -> &'static [Entry] {
    let Some(all) = DRINKS.get(s.name()).filter(|a| !a.is_empty()) else { return &[] };
    let cocktail = reg().default_of(s.name()).is_some_and(|b| is(b, "KtCocktailBlock"));
    if cocktail {
        return &all[0];
    }
    let l = brew_level(s) as usize;
    if l == 0 { &[] } else { &all[l.min(all.len()) - 1] }
}

/// 提示里列的效果（概率 ≥ 1 的）。
pub fn shown_entries(s: &Stack) -> Vec<&'static Entry> {
    drink_entries(s).iter().filter(|e| e.chance >= 1.0).collect()
}

/// 喝下去要在世界里做的（瞬间效果：MobEffect.isInstantenous）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Instant {
    /// ShriekAttackEffect：朝看的方向放音波。
    Shriek,
    /// UpsideDownEffect：16 格内的生物倒过来。
    UpsideDown,
    /// ZenithEffect：在地表以下就传送上去。
    Zenith,
}

/// 喝下去（DrinkBlockItem / CocktailBlockItem.addDrinkEffect；果汁桶 JuiceBucketItem：解掉蜂蜜能解的，就是中毒）。
/// 玩家身上的直接加，要动世界的返回。
pub fn drink(p: &mut Player, s: &Stack, packs: &[Vec<Slot>]) -> Vec<Instant> {
    let mut out = Vec::new();
    if s.name().ends_with("_bucket") && bucket_fluid(s.name()) > 2 {
        p.vitals.effects.retain(|e| e.0 != Effect::Poison);
        return out;
    }
    let entries: Vec<Entry> = if s.name() == "signature_cocktail" { signature(&shaker_items(packs, s.tag)).0 } else { drink_entries(s).to_vec() };
    for e in entries {
        if p.vitals.rand() >= e.chance {
            continue;
        }
        match e.effect.as_str() {
            // InstantenousMobEffect.applyInstantenousEffect：回 4 << 等级
            "instant_health" => p.vitals.heal_by((4u32 << e.amp.min(8)) as f32),
            "shriek_attack" => out.push(Instant::Shriek),
            "upside_down" => out.push(Instant::UpsideDown),
            "zenith" => out.push(Instant::Zenith),
            n => {
                if let Some(x) = Effect::parse(n) {
                    p.affect(x, e.seconds * 20, e.amp);
                }
            }
        }
    }
    out
}

/// GrassStealthEffect.notInGrassStealthPlant 的反面：庄稼长熟了，或者在 grass_stealth_plants 里。
pub fn stealth_plant(id: BlockId) -> bool {
    if is(id, "CropBlock") {
        num(id, "age") >= crate::grow::max_age(id)
    } else {
        btag(id, "kaleidoscope_tavern:grass_stealth_plants")
    }
}

// ---------------- 酒桶 ----------------

/// 3 层：底、中、顶（AttachFace FLOOR / WALL / CEILING）。
const LAYERS: [&str; 3] = ["floor", "wall", "ceiling"];

/// BarrelBlock.getOriginPos：底层正中那格。
pub fn barrel_origin(p: IVec3, id: BlockId) -> IVec3 {
    let y = LAYERS.iter().position(|l| reg().is(id, "layer", l)).unwrap_or(0) as i32;
    let i = num(id, "index") as i32;
    p - IVec3::new(i % 3 - 1, y, i / 3 - 1)
}

/// 酒桶的状态（方块实体 data / total）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Barrel {
    pub fluid: u16,
    pub kind: u16,
    pub open: bool,
    pub level: u8,
    /// 配方序号 + 1；VINEGAR = 没对上配方（出醋）。
    pub recipe: u16,
    pub time: i32,
}

const VINEGAR: u16 = 0xFFFF;

pub fn barrel_of(data: [u16; 4], total: [u16; 4]) -> Barrel {
    Barrel {
        fluid: data[0],
        kind: data[1],
        open: data[2] & 1 == 0,
        level: (data[2] >> 1).min(6) as u8,
        recipe: data[3],
        time: (total[0] as u32 | (total[1] as u32) << 16) as i32,
    }
}

const BARREL_CAP: u16 = 4000;
const CHECK: u64 = 97;

impl Barrel {
    fn brewing(&self) -> bool {
        self.level >= 1
    }

    fn maxed(&self) -> bool {
        self.level >= 6
    }

    fn recipe(&self) -> Option<&'static super::Recipe> {
        (self.recipe != 0 && self.recipe != VINEGAR).then(|| recipes("kaleidoscope_tavern:barrel").get(self.recipe as usize - 1)).flatten()
    }

    /// getBrewTimeForLevel：配方的 unit_time（默认 2400）× 等级；满级不算。
    fn time_for_level(&self) -> i32 {
        match self.recipe() {
            None => 2400 * self.level as i32,
            Some(_) if self.maxed() => -1,
            Some(r) => r.int("unit_time", 2400) as i32 * self.level as i32,
        }
    }

    /// getCurrentCarrier：配方要的容器；醋是空酒瓶。
    fn carrier(&self) -> Vec<BlockId> {
        match self.recipe() {
            Some(r) => r.raw["carrier"].as_array().into_iter().flatten().filter_map(|n| reg().item(n.as_str()?)).collect(),
            None => reg().item("empty_bottle").into_iter().collect(),
        }
    }

    /// 出的是什么。
    fn result(&self) -> Option<BlockId> {
        match self.recipe() {
            Some(r) => r.out.map(|s| s.id),
            None => reg().item("vinegar"),
        }
    }
}

/// StringUtil.formatTickDuration：m:ss（一小时以上 h:mm:ss）。
fn tick_duration(t: i32) -> String {
    let s = t.max(0) / 20;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

impl crate::place::Edits<'_> {
    fn barrel(&mut self, o: IVec3) -> Barrel {
        let b = self.entity(o);
        barrel_of(b.data, b.total)
    }

    fn set_barrel(&mut self, o: IVec3, v: &Barrel) {
        let b = self.entity(o);
        b.data = [v.fluid, v.kind, !v.open as u16 | (v.level as u16) << 1, v.recipe];
        let t = v.time as u32;
        (b.total[0], b.total[1]) = (t as u16, (t >> 16) as u16);
        if b.items.len() < 5 {
            b.items.resize(5, None);
        }
    }

    /// BarrelBlockEntity.tick：盖着、没满级时每 97 刻看一次（每个桶错开）：酿着就倒计时、到点升一级；
    /// 没酿、液体满了就对配方（对不上出 16 瓶醋），清掉原料和液体，从 1 级开始。
    pub(crate) fn tick_kt_barrel(&mut self, o: IVec3) {
        let mut v = self.barrel(o);
        if v.open || v.maxed() {
            return;
        }
        let off = (o.x.wrapping_mul(73_856_093) ^ o.y.wrapping_mul(19_349_663) ^ o.z.wrapping_mul(83_492_791)).rem_euclid(CHECK as i32) as u64;
        if (self.lv.time + off) % CHECK != 0 {
            return;
        }
        if v.brewing() {
            if v.time > 0 {
                v.time -= CHECK as i32;
            } else {
                v.level = (v.level + 1).min(6);
                v.time = v.time_for_level();
            }
            self.set_barrel(o, &v);
            return;
        }
        if v.fluid < BARREL_CAP {
            return;
        }
        let have: Vec<Stack> = self.entity(o).items.iter().take(4).flatten().copied().collect();
        let ids: Vec<BlockId> = have.iter().map(|s| s.id).collect();
        let list = recipes("kaleidoscope_tavern:barrel");
        let hit = list.iter().position(|r| {
            let same = fluid_of(r.raw["fluid"].as_str().unwrap_or("")) == v.kind;
            let empty = r.ins.iter().all(|i| i.is_empty());
            same && if empty { ids.is_empty() } else { matches(&r.ins, &ids) }
        });
        let out = match hit {
            Some(i) => {
                v.recipe = i as u16 + 1;
                // BarrelRecipe.assemble：原料最少的那格有几个就出几瓶（最多 16）
                let n = have.iter().map(|s| s.count).min().unwrap_or(16).min(16);
                list[i].out.map(|s| Stack { count: n, ..s })
            }
            None => {
                v.recipe = VINEGAR;
                Stack::named("vinegar", 16)
            }
        };
        v.level = 1;
        v.time = v.time_for_level();
        (v.fluid, v.kind) = (0, 0);
        self.set_barrel(o, &v);
        let b = self.entity(o);
        b.items.iter_mut().take(4).for_each(|s| *s = None);
        b.items[4] = out;
    }

    /// tip：快捷栏上面的话（message.kaleidoscope_tavern.barrel.*）。
    fn barrel_tip(h: &mut Hand, key: &'static str) {
        h.say = Some((key, vec![]));
    }

    /// BarrelBlock.useItemOn（只认主手）。
    pub(crate) fn use_kt_barrel(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        let o = barrel_origin(p, id);
        if kind(self.get(o)) != Kind::KtBarrel || !reg().is(self.get(o), "layer", "floor") {
            return Did::Pass;
        }
        let mut v = self.barrel(o);
        if !reg().is(id, "layer", "ceiling") {
            self.barrel_info(o, h);
            return Did::Done;
        }
        let up = o + IVec3::new(0, 2, 0);
        if !v.open {
            // openLid：酿着不能开
            if v.brewing() {
                Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.brewing_unable_to_open");
                return Did::Pass;
            }
            v.open = true;
            self.set_barrel(o, &v);
            self.lv.sound(up, "block.barrel.open", 1.0, 1.0);
            return Did::Done;
        }
        let lid = num(id, "index") == 4;
        let held = *h.held;
        if held.is_none() && !lid {
            // closeLid
            v.open = false;
            self.set_barrel(o, &v);
            self.lv.sound(up, "block.barrel.open", 1.0, 1.0);
            return Did::Done;
        }
        if !lid {
            return Did::Pass;
        }
        let name = held.map_or("", |s| s.name());
        let full = bucket_fluid(name);
        if full > 0 || name == "bucket" {
            if full > 0 && self.barrel_add_fluid(o, full, h) || self.barrel_take_fluid(o, h) {
                return Did::Done;
            }
            return Did::Pass;
        }
        if let Some(s) = held {
            if self.barrel_add(o, s, h) {
                return Did::Done;
            }
            return Did::Pass;
        }
        // removeIngredient：拿出最后一格
        if v.brewing() {
            return Did::Pass;
        }
        let b = self.entity(o);
        if let Some(i) = (0..4).rev().find(|&i| b.items.get(i).is_some_and(|s| s.is_some())) {
            let s = b.items[i].take().unwrap();
            h.give.push(s);
            self.lv.sound(up, "entity.item_frame.remove_item", 1.0, 1.0);
            return Did::Done;
        }
        Did::Pass
    }

    fn barrel_has_items(&mut self, o: IVec3) -> bool {
        self.entity(o).items.iter().take(4).any(|s| s.is_some())
    }

    /// addFluid：原料空着才能倒；一桶 1000，满 4000。
    fn barrel_add_fluid(&mut self, o: IVec3, t: u16, h: &mut Hand) -> bool {
        let mut v = self.barrel(o);
        if v.brewing() {
            return false;
        }
        if self.barrel_has_items(o) {
            Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.add_fluid_ingredient_not_empty");
            return false;
        }
        if v.fluid > 0 && v.kind != t || v.fluid + 1000 > BARREL_CAP {
            return false;
        }
        (v.fluid, v.kind) = (v.fluid + 1000, t);
        self.set_barrel(o, &v);
        h.spend();
        h.give.extend(Stack::named("bucket", 1));
        self.lv.sound(o + IVec3::new(0, 2, 0), bucket_sound(t, false), 1.0, 1.0);
        true
    }

    /// removeFluid：空桶舀一桶。
    fn barrel_take_fluid(&mut self, o: IVec3, h: &mut Hand) -> bool {
        let mut v = self.barrel(o);
        if v.brewing() || h.held.is_none_or(|s| s.name() != "bucket") {
            return false;
        }
        if self.barrel_has_items(o) {
            Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.remove_fluid_ingredient_not_empty");
            return false;
        }
        if v.fluid < 1000 || v.kind == 0 {
            return false;
        }
        let t = v.kind;
        v.fluid -= 1000;
        if v.fluid == 0 {
            v.kind = 0;
        }
        self.set_barrel(o, &v);
        h.spend();
        h.give.extend(Stack::named(BUCKETS[t as usize - 1], 1));
        self.lv.sound(o + IVec3::new(0, 2, 0), bucket_sound(t, true), 1.0, 1.0);
        true
    }

    /// addIngredient / addIngredientOnce：液体满了才能放；先往同样的那格塞，没有再找空格，每格最多 16。
    fn barrel_add(&mut self, o: IVec3, s: Stack, h: &mut Hand) -> bool {
        let v = self.barrel(o);
        if !v.open || v.brewing() {
            return false;
        }
        if v.fluid < BARREL_CAP {
            Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.add_ingredient_fluid_not_full");
            return false;
        }
        let b = self.entity(o);
        let cap = |t: &Stack| 16.min(t.max());
        let mut put = 0u8;
        let same = (0..4).find(|&i| b.items[i].is_some_and(|t| t.same(&s) && t.count < cap(&t)));
        if let Some(i) = same {
            let t = b.items[i].unwrap();
            put = (cap(&t) - t.count).min(s.count);
            b.items[i] = t.with(t.count + put);
        } else if let Some(i) = (0..4).find(|&i| b.items[i].is_none()) {
            put = cap(&s).min(s.count);
            b.items[i] = s.with(put);
        }
        if put == 0 {
            Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.add_ingredient_no_space");
            return false;
        }
        // 用掉放进去的那几个（创造模式也扣：原版 stack.shrink 不看模式）
        *h.held = s.with(s.count - put);
        self.lv.sound(o + IVec3::new(0, 2, 0), "entity.item_frame.add_item", 1.0, 1.0);
        true
    }

    /// tipBrewInfo：点下面两层看酿到哪了。
    fn barrel_info(&mut self, o: IVec3, h: &mut Hand) {
        let v = self.barrel(o);
        let out = self.entity(o).items.get(4).copied().flatten();
        if !v.brewing() {
            return Self::barrel_tip(h, "message.kaleidoscope_tavern.barrel.not_brewing");
        }
        let (id, n) = out.map_or((AIR, 0), |s| (s.id, s.count as i32));
        let mut args = vec![Arg::Item(id), Arg::Num(n), Arg::Key(level_key(v.level))];
        let key = if v.maxed() {
            "message.kaleidoscope_tavern.barrel.brew_info.full"
        } else {
            args.push(Arg::Text(tick_duration(v.time)));
            "message.kaleidoscope_tavern.barrel.brew_info.next"
        };
        h.say = Some((key, args));
    }

    /// BarrelBlock.getStateForPlacement：上面三层 3×3 都要能放，朝着人。
    pub(crate) fn kt_barrel_fits(&self, p: IVec3, c: &Ctx) -> bool {
        if p.y > world::WORLD_HEIGHT - 3 {
            return false;
        }
        (0..3).all(|y| (-1..=1).all(|z| (-1..=1).all(|x| (x, y, z) == (0, 0, 0) || self.replaceable(self.get(p + IVec3::new(x, y, z)), c))))
    }

    /// BarrelBlock.setPlacedBy：其余 26 格摆上。
    pub(crate) fn kt_barrel_placed(&mut self, p: IVec3, state: BlockId) {
        for y in 0..3 {
            for row in 0..3 {
                for col in 0..3 {
                    if (y, row, col) != (0, 1, 1) {
                        let s = with(with(state, "layer", LAYERS[y as usize]), "index", &(row * 3 + col).to_string());
                        self.set(p + IVec3::new(col - 1, y, row - 1), s);
                    }
                }
            }
        }
        let mut v = self.barrel(p);
        v.open = true;
        v.time = -1;
        self.set_barrel(p, &v);
    }

    /// BarrelBlock.handleRemove：拆一格整个桶都没（只有底层正中那格掉酒桶）。
    pub(crate) fn kt_barrel_remove(&mut self, p: IVec3, id: BlockId, drop: bool) {
        let o = barrel_origin(p, id);
        for y in 0..3 {
            for r in -1..=1 {
                for c in -1..=1 {
                    let q = o + IVec3::new(c, y, r);
                    let b = self.get(q);
                    if kind(b) == Kind::KtBarrel {
                        self.destroy(q, b, None, drop);
                    }
                }
            }
        }
    }

    // ---------------- 龙头接酒 ----------------

    /// canTapExtract：酿着、有产物，下面摆着或掉着对的容器。
    fn barrel_can_tap(&mut self, o: IVec3, tap: IVec3, h: Option<&mut Hand>) -> bool {
        let v = self.barrel(o);
        let out = self.entity(o).items.get(4).copied().flatten();
        let say = |h: Option<&mut Hand>, k: &'static str| {
            if let Some(h) = h {
                Self::barrel_tip(h, k);
            }
        };
        if !v.brewing() {
            say(h, "message.kaleidoscope_tavern.barrel.tap_extract_not_brewing");
            return false;
        }
        if out.is_none() {
            say(h, "message.kaleidoscope_tavern.barrel.tap_extract_empty");
            return false;
        }
        let carrier = v.carrier();
        if carrier.is_empty() {
            say(h, "message.kaleidoscope_tavern.barrel.tap_extract_invalid_container");
            return false;
        }
        let below = self.get(tap + vec(DOWN));
        if reg().item_id(below).is_some_and(|i| carrier.contains(&i)) || self.carrier_item(tap, &carrier).is_some() {
            return true;
        }
        say(h, if below == AIR { "message.kaleidoscope_tavern.barrel.tap_extract_empty_container" } else { "message.kaleidoscope_tavern.barrel.tap_extract_invalid_container" });
        false
    }

    /// findCarrierEntity：龙头下面那格里掉着的容器。
    fn carrier_item(&self, tap: IVec3, carrier: &[BlockId]) -> Option<usize> {
        let cell = tap + vec(DOWN);
        self.lv.loose.iter().position(|l| l.stack.is_some_and(|s| carrier.contains(&s.id)) && l.pos.floor().as_ivec3() == cell)
    }

    /// doTapExtract：取一瓶出来，下面摆着容器就换成酒，掉着的就扣一个、在下面摆一瓶（摆不下就掉出来）；取空了桶清零。
    fn barrel_tap(&mut self, o: IVec3, tap: IVec3) {
        let mut v = self.barrel(o);
        let Some(mut out) = self.entity(o).items.get(4).copied().flatten().filter(|_| v.brewing()) else { return };
        let Some(result) = v.result() else { return };
        let carrier = v.carrier();
        let below = tap + vec(DOWN);
        let bid = self.get(below);
        let placed = reg().item_id(bid).is_some_and(|i| carrier.contains(&i));
        let loose = if placed { None } else { self.carrier_item(tap, &carrier) };
        if !placed && loose.is_none() {
            return;
        }
        out.count -= 1;
        self.entity(o).items[4] = out.with(out.count);
        let stack = if is_bottle(result) { filled(result, v.level) } else { Stack::new(result, 1) };
        if let Some(k) = loose {
            let l = self.lv.loose[k].stack.unwrap();
            self.lv.loose[k].stack = l.with(l.count - 1);
        }
        let block = reg().default_of(crate::item::name(result));
        let free = placed || self.get(below) == AIR;
        match block {
            Some(b) if free => {
                let b = if reg().block(b).has("facing") && reg().block(bid).has("facing") { face(b, facing_of(bid)) } else { b };
                self.set(below, b);
                if kind(b) == Kind::KtDrink {
                    let e = self.entity(below);
                    e.items.resize(4, None);
                    e.items[0] = Some(stack);
                }
            }
            _ => {
                if placed {
                    self.set(below, AIR);
                }
                self.pop(below, stack);
            }
        }
        // resetIfOutputEmpty
        if self.entity(o).items[4].is_none() {
            v = Barrel { open: v.open, time: -1, ..Barrel::default() };
            self.set_barrel(o, &v);
            self.entity(o).items.iter_mut().for_each(|s| *s = None);
        }
    }

    // ---------------- 龙头 ----------------

    /// 龙头后面那格能接什么（TapBehaviorManager）：0 没有。
    fn tap_source(&self, tap: IVec3, id: BlockId) -> (IVec3, BlockId, u8) {
        let q = tap + vec(opposite(facing_of(id)));
        let s = self.get(q);
        let n = reg().block(s).name;
        let k = match n {
            _ if kind(s) == Kind::KtBarrel => 1,
            "water_cauldron" => 2,
            "lava_cauldron" => 3,
            "bee_nest" | "beehive" => 4,
            "dragon_head" | "dragon_wall_head" => 5,
            "melon" => 6,
            _ if on(s, "waterlogged") => 7,
            _ => 0,
        };
        (q, s, k)
    }

    /// ITapBehavior.isMatch。
    fn tap_match(&mut self, tap: IVec3, id: BlockId, h: Option<&mut Hand>) -> bool {
        let (q, s, k) = self.tap_source(tap, id);
        let below = self.get(tap + vec(DOWN));
        let bn = reg().block(below).name;
        let bottle = bn == "empty_bottle";
        let cauldron = bn == "cauldron";
        let water_cauldron = bn == "water_cauldron" && num(below, "level") < 3;
        match k {
            // BarrelTapBehavior：只认中层正对着朝向的那格（北 1、南 7、西 3、东 5），朝向和龙头一样
            1 => {
                let f = facing_of(s);
                let want = match DIR_NAMES[f] {
                    "north" => 1,
                    "south" => 7,
                    "west" => 3,
                    _ => 5,
                };
                if !reg().is(s, "layer", "wall") || num(s, "index") != want || facing_of(id) != f {
                    return false;
                }
                let o = barrel_origin(q, s);
                kind(self.get(o)) == Kind::KtBarrel && self.barrel_can_tap(o, tap, h)
            }
            2 | 7 => cauldron || bottle || water_cauldron,
            // InfiniteLavaFromTap 默认开：空炼药锅也行
            3 => cauldron || bottle,
            4 => num(s, "honey_level") > 0 && bottle,
            5 | 6 => bottle,
            _ => false,
        }
    }

    /// TapBlock.useItemOn：开着就关；关着就试着开。
    pub(crate) fn use_kt_tap(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        if on(id, "open") {
            self.set(p, withb(id, "open", false));
            self.lv.sound(p, "block.iron_trapdoor.close", 1.0, 0.8);
            return Did::Done;
        }
        self.tap_open(p, id, Some(h));
        Did::Done
    }

    /// tryOpen：后面接得上就开始接（30 刻后接好），不然空开一下（5 刻冒白烟后自己关）。
    fn tap_open(&mut self, p: IVec3, id: BlockId, h: Option<&mut Hand>) {
        let (q, s, k) = self.tap_source(p, id);
        if k != 0 && self.tap_match(p, id, h) {
            // onStartExtract：岩浆、蜂蜜、出燃烧瓶的桶滴岩浆色，别的滴水
            let lava = match k {
                1 => {
                    let o = barrel_origin(q, s);
                    self.entity(o).items.get(4).copied().flatten().is_some_and(|x| x.name() == "molotov")
                }
                3 | 4 => true,
                _ => false,
            };
            let b = self.entity(p);
            b.data = [1, 0, if lava { 2 } else { 1 }, 0];
            self.set(p, withb(id, "open", true));
            self.lv.sound(p, "block.iron_trapdoor.open", 1.0, 0.8);
            self.lv.schedule(p, 30, 0, false);
        } else {
            self.set(p, withb(id, "open", true));
            self.lv.sound(p, "block.iron_trapdoor.open", 1.0, 0.8);
            self.entity(p).data = [2, 0, 0, 0];
        }
    }

    /// TapBlock.neighborChanged：自己或上面一格来红石信号的那一下打开。
    pub(crate) fn kt_tap_signal(&mut self, p: IVec3, id: BlockId) {
        let v = self.powered(p) || self.powered(p + vec(UP));
        let was = on(id, "triggered");
        if v && !was {
            if !on(id, "open") {
                self.tap_open(p, id, None);
            }
            let now = self.get(p);
            self.set(p, withb(now, "triggered", true));
        } else if !v && was {
            self.set(p, withb(id, "triggered", false));
        }
    }

    /// TapBlockEntity.tick：接酒的前 5 刻滴，30 刻后不滴；空开的每 2 刻冒朵云，5 刻后关上。
    pub(crate) fn tick_kt_tap(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "open") {
            return;
        }
        let b = self.entity(p);
        b.data[1] += 1;
        let [state, t, drip, _] = b.data;
        let at = p.as_dvec3() + DVec3::new(0.5, 0.25, 0.5);
        match state {
            1 if drip != 0 => {
                if t > 30 {
                    self.entity(p).data = [0; 4];
                } else if t <= 5 {
                    self.lv.puff(if drip == 2 { "tap_drip_lava" } else { "tap_drip_water" }, at, DVec3::ZERO, 1);
                }
            }
            2 => {
                if t % 2 == 0 {
                    self.lv.puff("cloud", at, DVec3::splat(0.1), 1);
                }
                if t > 5 {
                    self.entity(p).data = [0; 4];
                    self.set(p, withb(id, "open", false));
                    self.lv.sound(p, "block.iron_trapdoor.close", 1.0, 0.8);
                }
            }
            _ => {}
        }
    }

    /// TapBlock.tick（开了 30 刻）：关上，后面还接得上就把东西接到下面（onEndExtract）。
    pub(crate) fn kt_tap_done(&mut self, p: IVec3, id: BlockId) {
        if !on(id, "open") {
            return;
        }
        self.set(p, withb(id, "open", false));
        self.lv.sound(p, "block.iron_trapdoor.close", 1.0, 0.8);
        self.entity(p).data = [0; 4];
        let (q, s, k) = self.tap_source(p, id);
        if k == 0 || !self.tap_match(p, id, None) {
            return;
        }
        let below = p + vec(DOWN);
        let bn = reg().block(self.get(below)).name;
        let brew = |e: &mut Self| e.lv.sound(below, "block.brewing_stand.brew", 1.0, 1.0);
        match k {
            1 => {
                self.barrel_tap(barrel_origin(q, s), p);
                brew(self);
            }
            2 | 7 if bn == "cauldron" || bn == "water_cauldron" => {
                self.set(below, with(base("water_cauldron"), "level", "3"));
                self.lv.sound(below, "entity.axolotl.splash", 1.0, 1.0);
            }
            3 if bn == "cauldron" => {
                self.set(below, base("lava_cauldron"));
                self.lv.sound(below, "block.lava.pop", 1.0, 1.0);
            }
            _ if bn == "empty_bottle" => {
                let to = match k {
                    2 | 7 => "tavern_water_bottle",
                    3 => "molotov",
                    4 => "tavern_honey_bottle",
                    5 => "dragon_breath_bottle",
                    _ => "watermelon_juice",
                };
                if k == 4 {
                    self.set(q, with(s, "honey_level", &(num(s, "honey_level") - 1).to_string()));
                }
                self.set(below, base(to));
                if k == 6 {
                    let e = self.entity(below);
                    e.items.resize(4, None);
                    e.items[0] = Stack::named("watermelon_juice", 1);
                }
                brew(self);
            }
            _ => return,
        }
        // ITapBehavior.sendParticles
        self.lv.puff("wax_off", p.as_dvec3() + DVec3::new(0.5, -0.5, 0.5), DVec3::splat(0.25), 10);
    }

    // ---------------- 压榨桶 ----------------

    /// PressingTubBlock.useItemOn：空手拿出 1 个（潜行 64 个）；拿着桶舀 1000；不然放进去。
    pub(crate) fn use_kt_tub(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let at = p;
        let b = self.entity(p);
        if b.items.is_empty() {
            b.items.resize(1, None);
        }
        let Some(s) = *h.held else {
            let n = if h.shift { 64 } else { 1 };
            let Some(t) = self.entity(p).items[0] else { return Did::Pass };
            let k = n.min(t.count);
            self.entity(p).items[0] = t.with(t.count - k);
            h.give.extend(t.with(k));
            let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
            self.lv.sound(at, "entity.item_frame.remove_item", v, pitch);
            return Did::Done;
        };
        // getResult：满 1000 才能舀（FluidUtils.fillItem 只认空桶）
        let [amount, t, ..] = self.entity(p).data;
        if amount >= 1000 && s.name() == "bucket" && t != 0 {
            let b = self.entity(p);
            (b.data[0], b.data[1]) = (amount - 1000, if amount == 1000 { 0 } else { t });
            h.spend();
            h.give.extend(Stack::named(BUCKETS[t as usize - 1], 1));
            self.lv.sound(at, bucket_sound(t, true), 1.0, 1.0);
            return Did::Done;
        }
        // addIngredient：一格最多 64（物品自己的上限）
        let slot = &mut self.entity(p).items[0];
        let have = match slot {
            Some(x) if !x.same(&s) => return Did::Pass,
            Some(x) => x.count,
            None => 0,
        };
        let put = s.max().saturating_sub(have).min(s.count);
        if put == 0 {
            return Did::Pass;
        }
        *slot = s.with(have + put);
        *h.held = s.with(s.count - put);
        let (v, pitch) = (0.5 + self.float(), self.float() * 0.7 + 0.6);
        self.lv.sound(at, "entity.item_frame.add_item", v, pitch);
        Did::Done
    }

    /// PressingTubBlock.fallOn → press：从 0.5 格以上摔上来踩一下；对得上配方就出 125 果汁、少一个料。返回有没有踩出东西。
    pub(crate) fn kt_tub_press(&mut self, p: IVec3, id: BlockId, distance: f64) -> bool {
        if on(id, "tilt") || distance < 0.5 {
            return false;
        }
        let at = p.as_dvec3() + 0.5;
        let s = self.entity(p).items.first().copied().flatten();
        let [amount, t, ..] = self.entity(p).data;
        let Some(s) = s else {
            self.tub_effect(at, if amount > 0 { 0 } else { 1 }, None);
            return false;
        };
        let hit = recipes("kaleidoscope_tavern:pressing_tub").iter().find(|r| r.ins.first().is_some_and(|i| i.contains(&s.id)));
        let Some(r) = hit else {
            self.tub_effect(at, 1, Some(s));
            self.tub_spill(p);
            return false;
        };
        let want = fluid_of(r.raw["fluid"].as_str().unwrap_or(""));
        if amount > 0 && t != want {
            self.tub_effect(at, 1, Some(s));
            self.tub_spill(p);
            return false;
        }
        if amount >= 1000 {
            self.tub_effect(at, 2, None);
            return false;
        }
        let add = r.int("fluid_amount", 125) as u16;
        let b = self.entity(p);
        (b.data[0], b.data[1]) = ((amount + add).min(1000), want);
        b.items[0] = s.with(s.count - 1);
        self.tub_effect(at, 0, Some(s));
        true
    }

    /// playSuccess / playFail / playFinishedPressEffect：0 成了（史莱姆落地声）、1 不成（木头落地声）、2 满了（蜂蜜块）。
    fn tub_effect(&mut self, at: DVec3, k: u8, s: Option<Stack>) {
        let (v, pitch) = (0.5 + self.float(), self.float() * 0.3 + 0.7);
        let snd = ["block.slime_block.fall", "block.wood.fall", "block.honey_block.hit"][k as usize];
        self.lv.sound(at.floor().as_ivec3(), snd, v, pitch);
        let spread = DVec3::new(0.25, 0.2, 0.25);
        match (k, s) {
            (_, Some(s)) => self.lv.events.push(crate::level::Event::Bits { id: s.id, pos: at, count: 10 }),
            (1, None) => self.lv.events.push(crate::level::Event::Bits { id: reg().item("pressing_tub").unwrap_or(AIR), pos: at, count: 10 }),
            _ => self.lv.puff("rain", at, spread, 10),
        }
    }

    /// dropContents（PressingTubDropContentsOnNonJuiceable 默认开）：东西往八个方向撒出去。
    fn tub_spill(&mut self, p: IVec3) {
        let Some(s) = self.entity(p).items.first_mut().and_then(|x| x.take()) else { return };
        let n = 8.min(s.count as usize);
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let dirs = [(1.0, 0.0), (k, k), (0.0, 1.0), (-k, k), (-1.0, 0.0), (-k, -k), (0.0, -1.0), (k, -k)];
        let (base, rem) = (s.count as usize / n, s.count as usize % n);
        for (i, (dx, dz)) in dirs.iter().take(n).enumerate() {
            let c = (base + (i < rem) as usize) as u8;
            let pos = p.as_dvec3() + DVec3::new(0.5 + dx * 0.3, 0.5 + self.float() as f64 * 0.1, 0.5 + dz * 0.3);
            let vel = DVec3::new(dx * 0.15, 0.1, dz * 0.15);
            self.lv.events.push(crate::level::Event::Throw { pos, vel, stack: Stack { count: c, ..s } });
        }
    }

    // ---------------- 瓶子、酒 ----------------

    /// BottleBlock.useWithoutItem（主手拿什么都行，潜行拿着东西走不到这）：整个拿起来；
    /// DrinkBlock.useItemOn：空手一瓶瓶拿（最后放的先拿）。GlasswareBlock：只有空手拿得起。
    pub(crate) fn use_kt_bottle(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let k = kind(id);
        if k == Kind::KtDrink && h.held.is_none() {
            let b = self.entity(p);
            b.items.resize(4, None);
            if let Some(i) = (0..4).rev().find(|&i| b.items[i].is_some()) {
                let s = b.items[i].take().unwrap();
                h.give.push(s);
                self.lv.sound(p, "block.glass.place", 1.0, 1.0);
            }
            let n = num(id, "count");
            if n > 1 {
                self.set(p, with(id, "count", &(n - 1).to_string()));
            } else {
                self.set(p, AIR);
            }
            return Did::Done;
        }
        if k == Kind::KtGlass && h.held.is_some() || h.hotbar.is_none() {
            return Did::Pass;
        }
        let list = self.drops(p, id, None);
        h.give.extend(list);
        self.set(p, self.leftover(id));
        self.lv.sound(p, "block.stone.place", 1.0, 1.0);
        Did::Done
    }

    /// DrinkBlockItem.useOn → tryIncreaseCount：点同一种酒、还没摆满就加一瓶（潜行才走得到这）。
    pub(crate) fn kt_add_drink(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> bool {
        let Some(s) = *h.held else { return false };
        if kind(id) != Kind::KtDrink || reg().default_of(s.name()).is_none_or(|b| reg().state(b).block != reg().state(id).block) {
            return false;
        }
        let max = reg().block(id).props.iter().find(|x| x.name == "count").and_then(|x| x.values.iter().filter_map(|v| v.parse::<u32>().ok()).max()).unwrap_or(1);
        let n = num(id, "count");
        if n >= max {
            return false;
        }
        let b = self.entity(p);
        b.items.resize(4, None);
        if let Some(i) = (0..4).find(|&i| b.items[i].is_none()) {
            b.items[i] = s.with(1);
        }
        self.set(p, with(id, "count", &(n + 1).to_string()));
        self.lv.sound(p, "block.glass.place", 1.0, 0.8);
        h.spend();
        true
    }

    /// 森罗酒馆方块的放置（getStateForPlacement）；不是酒馆的返回 None。
    pub(crate) fn kt_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        let water = reg().block(self.get(p)).name == "water" && num(self.get(p), "level") == 0;
        let wl = |s: BlockId| if reg().block(s).has("waterlogged") { withb(s, "waterlogged", water) } else { s };
        Some(match kind(id) {
            Kind::KtDrink | Kind::KtBottle | Kind::KtGlass | Kind::KtSignature => Some(wl(face(id, opposite(c.facing())))),
            Kind::KtBarrel => self.kt_barrel_fits(p, c).then(|| with(with(face(id, opposite(c.facing())), "layer", "floor"), "index", "4")),
            // 点侧面就斜着靠上去（tilt），点上下面朝着人
            Kind::KtTub => {
                let side = horizontal(c.u.face);
                let f = if side { c.u.face } else { opposite(c.facing()) };
                Some(wl(withb(face(id, f), "tilt", side)))
            }
            Kind::KtTrellis => Some(self.kt_trellis_placement(id, c)),
            Kind::KtHolder | Kind::KtTilted | Kind::KtCircular => Some(withb(face(id, opposite(c.facing())), "powered", self.powered(p))),
            Kind::KtCellar => Some(withb(self.kt_cabinet_position(face(id, opposite(c.facing())), p), "powered", self.powered(p))),
            Kind::KtBarCab => Some(self.kt_cabinet_position(face(id, opposite(c.facing())), p)),
            Kind::KtGlassHolder => Some(face(id, opposite(c.facing()))),
            Kind::KtTap => {
                let f = if horizontal(c.u.face) { c.u.face } else { opposite(c.facing()) };
                Some(wl(face(id, f)))
            }
            _ => return self.kt_deco_placement(id, c),
        })
    }
}

/// 一瓶的说明行（BottleBlockItem.appendHoverText 的等级那行用）：有等级才有。
pub fn tooltip_level(s: &Slot) -> Option<u8> {
    s.as_ref().map(brew_level).filter(|&l| l > 0)
}

/// ZenithEffect.performEffect：脚下这一列 MOTION_BLOCKING 高度以下就传送上去，掉落清零，给饥饿 30 秒。
pub fn zenith(p: &mut Player, w: &impl crate::Blocks) {
    let b = p.pos.floor().as_ivec3();
    let solid = |y: i32| {
        let id = w.block(b.x, y, b.z);
        reg().state(id).flag(world::blocks::flag::BLOCKS_MOTION) || crate::fluid::fluid_of(id).is_some()
    };
    let Some(top) = (0..world::WORLD_HEIGHT).rev().find(|&y| solid(y)) else { return };
    let surface = top + 1;
    if b.y >= surface {
        return;
    }
    p.sound("item.chorus_fruit.teleport", 1.0, 1.0, 0.0);
    let q = DVec3::new(b.x as f64 + 0.5, surface as f64, b.z as f64 + 0.5);
    (p.pos, p.old_pos, p.fall_distance) = (q, q, 0.0);
    p.sound("item.chorus_fruit.teleport", 1.0, 1.0, 0.0);
    p.affect(Effect::Hunger, 600, 0);
}

// ---------------- 调酒 ----------------

/// ChatFormatting 的 16 色，§0..§f 的顺序（cocktail_ingredient_<色> 标签）。
pub const COLOR_NAMES: [&str; 16] = ["black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple", "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white"];
pub const COLOR_RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];

/// ColorUtils.ITEM_COLOR_CACHE：在哪个 cocktail_ingredient_<色> 标签里（§ 码）。
pub fn ingredient_color(id: BlockId) -> Option<u8> {
    static TAGS: LazyLock<[String; 16]> = LazyLock::new(|| COLOR_NAMES.map(|c| format!("kaleidoscope_tavern:cocktail_ingredient_{c}")));
    TAGS.iter().position(|t| super::itag(id, t)).map(|i| i as u8)
}

/// 雪克杯里装几样（ShakerItem.STORAGE_SIZE）；第 4 格放摇出来的。
pub const SHAKER_SLOTS: usize = 3;

/// 雪克杯物品里的东西：三样料 + 摇出来的（tag 指 Level.packs）。
pub fn shaker_items(packs: &[Vec<Slot>], tag: u32) -> Vec<Slot> {
    let mut v = (tag as usize).checked_sub(1).and_then(|i| packs.get(i)).cloned().unwrap_or_default();
    v.resize(SHAKER_SLOTS + 1, None);
    v
}

/// ShakerItem.releaseUsing：按着摇了几刻 → 摇出什么（不到 19 刻不算）。
pub fn shake_result(items: &[Slot], used: u32) -> Option<Stack> {
    let named = |n: &str| Stack::named(n, 1);
    match used {
        0..19 => None,
        19..69 => named("mystery_cocktail"),
        69..89 => named("signature_cocktail"),
        // handRecipe：配方对上就是那杯，对不上是特调
        89..99 => {
            let have: Vec<BlockId> = items.iter().take(SHAKER_SLOTS).flatten().map(|s| s.id).collect();
            recipes("kaleidoscope_tavern:shaker").iter().find(|r| matches(&r.ins, &have)).and_then(|r| r.out).or_else(|| named("signature_cocktail"))
        }
        _ => named("mystery_cocktail"),
    }
}

/// CocktailEffectHelper.collectFromStorage + mergeEffects、ColorUtils.mixColors：特调的效果（同种效果时长相加 ×1.2，等级、概率取大）和颜色。
pub fn signature(items: &[Slot]) -> (Vec<Entry>, u32) {
    let (mut list, mut colors): (Vec<Entry>, Vec<u8>) = (Vec::new(), Vec::new());
    for s in items.iter().take(SHAKER_SLOTS).flatten() {
        // 药水：白色，效果取药水自带的（水瓶没有）
        if s.name() == "water_bottle" {
            colors.push(15);
            continue;
        }
        colors.extend(ingredient_color(s.id));
        let l = brew_level(s) as usize;
        if l > 0
            && let Some(all) = DRINKS.get(s.name()).filter(|a| !a.is_empty())
        {
            list.extend(all[l.min(all.len()) - 1].iter().cloned());
        }
    }
    let mut merged: Vec<Entry> = Vec::new();
    for e in list {
        match merged.iter_mut().find(|m| m.effect == e.effect) {
            Some(m) => {
                m.seconds += e.seconds;
                m.amp = m.amp.max(e.amp);
                m.chance = m.chance.max(e.chance);
            }
            None => merged.push(e),
        }
    }
    for m in &mut merged {
        m.seconds = (m.seconds as f32 * 1.2) as i32;
    }
    let color = if colors.is_empty() {
        0xFFFFFF
    } else {
        let n = colors.len() as u32;
        let sum = |sh: u32| colors.iter().map(|&c| COLOR_RGB[c as usize] >> sh & 255).sum::<u32>() / n;
        sum(16) << 16 | sum(8) << 8 | sum(0)
    };
    (merged, color)
}

/// 特调鸡尾酒（物品 tag / 方块实体都存着三样料）：颜色。没存东西是 SignatureCocktailBlockItem 的默认蓝。
pub fn signature_color(packs: &[Vec<Slot>], tag: u32) -> u32 {
    if tag == 0 { 0x5555FF } else { signature(&shaker_items(packs, tag)).1 }
}

impl Edits<'_> {
    /// ShakerBlock.useItemOn：空手整个拿走（连里面的东西）；拿着 cocktail_ingredient 就往里加。只认主手。
    pub(crate) fn use_kt_shaker(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        let Some(s) = *h.held else {
            let list = self.drops(p, id, None);
            h.give.extend(list);
            self.set(p, AIR);
            self.lv.sound(p, "block.lantern.break", 1.0, 1.0);
            return Did::Done;
        };
        if !super::itag(s.id, "kaleidoscope_tavern:cocktail_ingredient") {
            return Did::Pass;
        }
        self.kt_shaker_add(p, s, h);
        Did::Done
    }

    /// ShakerBlockEntity.addIngredient：三格各放一个；酒要酿到 4 级以上；倒出来的瓶子 / 杯子还给人。
    fn kt_shaker_add(&mut self, p: IVec3, s: Stack, h: &mut Hand) -> bool {
        let b = self.entity(p);
        b.items.resize(SHAKER_SLOTS + 1, None);
        let Some(slot) = (0..SHAKER_SLOTS).find(|&i| b.items[i].is_none()) else { return false };
        if is_bottle(s.id) && brew_level(&s) < 4 {
            h.say = Some(("message.kaleidoscope_tavern.shaker.brew_level_too_low", Vec::new()));
            return false;
        }
        self.entity(p).items[slot] = s.with(1);
        let left = crate::vitals::food(s.name()).and_then(|f| f.left).filter(|_| reg().default_of(s.name()).is_some_and(|b| kind(b) == Kind::KtDrink || is(b, "KtCocktailBlock")));
        if let Some(c) = left.or((s.name() == "water_bottle").then_some("glass_bottle")) {
            h.give.extend(Stack::named(c, 1));
            self.lv.sound(p, "item.bottle.empty", 0.75, 1.0);
        } else {
            self.lv.sound(p, "entity.item_frame.add_item", 0.75, 1.0);
        }
        h.spend();
        // putState.start：放料时晃一下（记下开始的刻）
        let t = self.lv.time as u32;
        let b = self.entity(p);
        (b.data[0], b.data[1]) = (t as u16, (t >> 16) as u16 | 0x8000);
        self.lv.puff("bubble_pop", p.as_dvec3() + DVec3::new(0.5, 0.75, 0.5), DVec3::new(0.2, 0.3, 0.2), 8);
        true
    }

    /// ShakerItem.useOn → pourResult：摇好了的雪克杯点空鸡尾酒杯，倒成那杯（特调记下三样料），雪克杯清空。
    pub(crate) fn kt_pour(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> bool {
        let Some(s) = *h.held else { return false };
        let items = shaker_items(&self.lv.packs, s.tag);
        let Some(out) = items[SHAKER_SLOTS] else { return false };
        let Some(b) = reg().default_of(out.name()) else { return false };
        let b = if reg().block(b).has("facing") { face(b, facing_of(id)) } else { b };
        let b = if reg().block(b).has("waterlogged") { withb(b, "waterlogged", on(id, "waterlogged")) } else { b };
        self.set(p, b);
        if is(b, "KtSignatureCocktailBlock") {
            self.entity(p).items = items[..SHAKER_SLOTS].to_vec();
        }
        *h.held = Some(Stack { tag: 0, ..s });
        self.lv.puff("effect", p.as_dvec3() + 0.5, DVec3::splat(0.1), 20);
        self.lv.sound(p, "item.bottle.fill", 1.0, 1.0);
        true
    }
}

// ---------------- 葡萄：藤架、葡萄藤架、葡萄、野葡萄藤 ----------------

/// ITrellis：藤架和三种葡萄藤架。
fn trellis(id: BlockId) -> bool {
    matches!(kind(id), Kind::KtTrellis | Kind::KtVineTrellis)
}

/// ITrellis.getTypeForPlacement：两三根轴有邻居就照邻居，只有一根轴看点的哪一面。
fn trellis_place_type(has: [bool; 3], click: usize) -> &'static str {
    let [x, y, z] = has;
    match (x, y, z) {
        (true, true, true) => "six_direction",
        (true, true, _) => "cross_east_west",
        (_, true, true) => "cross_north_south",
        (true, _, true) => "cross_up_down",
        (true, _, _) => ["east_west", "cross_east_west", "cross_up_down"][click],
        (_, true, _) => ["cross_east_west", "single", "cross_north_south"][click],
        (_, _, true) => ["cross_up_down", "cross_north_south", "north_south"][click],
        _ => ["east_west", "single", "north_south"][click],
    }
}

/// ITrellis.updateType：自己那根轴不丢，别的轴按邻居加减。
fn trellis_update_type(cur: &str, has: [bool; 3]) -> &'static str {
    let [x, y, z] = has;
    match cur {
        "single" => if x && z { "six_direction" } else if x { "cross_east_west" } else if z { "cross_north_south" } else { "single" },
        "north_south" => if x && y { "six_direction" } else if x { "cross_up_down" } else if y { "cross_north_south" } else { "north_south" },
        "east_west" => if y && z { "six_direction" } else if y { "cross_east_west" } else if z { "cross_up_down" } else { "east_west" },
        "cross_north_south" => if x { "six_direction" } else if z && y { "cross_north_south" } else if z { "north_south" } else { "single" },
        "cross_east_west" => if z { "six_direction" } else if x && y { "cross_east_west" } else if x { "east_west" } else { "single" },
        "cross_up_down" => if y { "six_direction" } else if x && z { "cross_up_down" } else if x { "east_west" } else { "north_south" },
        _ => {
            if x && y && z {
                "six_direction"
            } else if x && y {
                "cross_east_west"
            } else if y && z {
                "cross_north_south"
            } else if x && z {
                "cross_up_down"
            } else if x {
                "east_west"
            } else if z {
                "north_south"
            } else {
                "single"
            }
        }
    }
}

/// 葡萄藤架长出来的葡萄 / 葡萄剪下来给的果子（普通、冰、金）。
fn grape_crop_of(vine: BlockId) -> &'static str {
    match reg().block(vine).name {
        "ice_grapevine_trellis" => "ice_grape_crop",
        "gold_grapevine_trellis" => "gold_grape_crop",
        _ => "grape_crop",
    }
}

fn grape_of(crop: BlockId) -> &'static str {
    match reg().block(crop).name {
        "ice_grape_crop" => "ice_grape",
        "gold_grape_crop" => "gold_grape",
        _ => "grape",
    }
}

fn set_num(id: BlockId, p: &str, v: u32) -> BlockId {
    with(id, p, &v.to_string())
}

/// GrapevineTrellisBlock 的 CHECK_DIRECTION：先往上，再东西南北。
const VINE_SPREAD: [usize; 5] = [UP, E, W, S, N];

impl Edits<'_> {
    /// ITrellis.axisHasTrellis：x / y / z 轴两头有没有藤架。
    fn trellis_axes(&self, p: IVec3) -> [bool; 3] {
        let mut has = [false; 3];
        for d in 0..6 {
            if trellis(self.get(p + vec(d))) {
                has[axis(d)] = true;
            }
        }
        has
    }

    pub(crate) fn kt_trellis_placement(&self, id: BlockId, c: &Ctx) -> BlockId {
        let p = c.pos;
        let t = trellis_place_type(self.trellis_axes(p), axis(c.u.face));
        withb(with(id, "type", t), "waterlogged", self.water_at(p))
    }

    /// 藤架、葡萄藤架、葡萄的 updateShape；不归这里管返回 None。
    pub(crate) fn kt_shape(&self, id: BlockId, p: IVec3, _d: usize, _n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            Kind::KtTrellis | Kind::KtVineTrellis => {
                let cur = reg().get(id, "type").unwrap_or("single");
                with(id, "type", trellis_update_type(cur, self.trellis_axes(p)))
            }
            Kind::KtCellar | Kind::KtBarCab if axis(_d) == axis(cw(facing_of(id))) => self.kt_cabinet_position(id, p),
            _ => return self.kt_deco_shape(id, p, _d, _n),
        })
    }

    /// 生长概率（GrowPerTickProbability）：冰葡萄在冷的地方（基础气温 < 0.15）、金葡萄在热的地方（> 1.0）0.8，别的 0.25。
    fn grape_odds(&self, p: IVec3, id: BlockId) -> f32 {
        let t = self.world.climate(p.x, p.z).temp;
        let n = reg().block(id).name;
        if n.starts_with("ice_") && t < 0.15 || n.starts_with("gold_") && t > 1.0 { 0.8 } else { 0.25 }
    }

    /// GrapevineTrellisBlock.canGrow：单根没长满、或者长满了能往旁边空藤架爬 / 下面能挂葡萄。
    fn vine_can_grow(&self, p: IVec3, id: BlockId) -> bool {
        if num(id, "age") < 3 {
            return true;
        }
        let free = |e: &Self, q: IVec3| {
            let s = e.get(q);
            kind(s) == Kind::KtTrellis && !on(s, "waxed")
        };
        VINE_SPREAD.iter().any(|&d| free(self, p + vec(d))) || p.y >= 1 && self.get(p + vec(DOWN)) == AIR
    }

    /// GrapevineTrellisBlock.doGrow。
    fn vine_grow(&mut self, p: IVec3, id: BlockId) {
        let age = num(id, "age");
        if age < 3 {
            // 单根一级级长；别的形态直接长满
            let next = if reg().is(id, "type", "single") { age + 1 } else { 3 };
            self.set(p, set_num(id, "age", next));
            return;
        }
        for d in VINE_SPREAD {
            let q = p + vec(d);
            let s = self.get(q);
            if kind(s) == Kind::KtTrellis && !on(s, "waxed") {
                let t = reg().get(s, "type").unwrap_or("single");
                let grown = withb(set_num(with(reg().block(id).base, "type", t), "age", if d == UP { 0 } else { 3 }), "waterlogged", on(s, "waterlogged"));
                self.set(q, grown);
                return;
            }
        }
        if p.y >= 1 && self.get(p + vec(DOWN)) == AIR {
            self.set(p + vec(DOWN), base(grape_crop_of(id)));
        }
    }

    /// 葡萄的随机刻：藤架、葡萄、野葡萄藤；不归这里管返回 false。
    pub(crate) fn kt_random_tick(&mut self, p: IVec3, id: BlockId) -> bool {
        match kind(id) {
            Kind::KtVineTrellis => {
                if (self.float() as f32) < self.grape_odds(p, id) && self.vine_can_grow(p, id) {
                    self.vine_grow(p, id);
                }
            }
            Kind::KtGrape => {
                let age = num(id, "age");
                if age < 5 && (self.float() as f32) < self.grape_odds(p, id) {
                    let n = age + 1 + self.int(2) as u32;
                    self.set(p, set_num(id, "age", n.min(5)));
                }
            }
            // WildGrapevineBlock.randomTick：剪过就不长；GrowingPlantHeadBlock：0.15 的机会往下长一格
            Kind::KtWildVine => {
                let q = p + vec(DOWN);
                if !on(id, "sheared") && num(id, "age") < 25 && self.float() < 0.15 && q.y >= 0 && self.get(q) == AIR {
                    self.set(q, set_num(id, "age", num(id, "age") + 1));
                }
            }
            _ => return false,
        }
        true
    }

    /// 骨粉；不归这里管返回 None。
    pub(crate) fn kt_bone_meal(&mut self, p: IVec3, id: BlockId) -> Option<bool> {
        Some(match kind(id) {
            Kind::KtVineTrellis => {
                if !self.vine_can_grow(p, id) {
                    return Some(false);
                }
                self.vine_grow(p, id);
                true
            }
            Kind::KtGrape => {
                let age = num(id, "age");
                if age >= 5 {
                    return Some(false);
                }
                let n = age + 1 + self.int(2) as u32;
                self.set(p, set_num(id, "age", n.min(5)));
                true
            }
            // 野葡萄藤：茎找到最下面的头，头没剪过、下面是空气就长一格
            Kind::KtWildVine | Kind::KtWildVineBody => {
                let mut h = p;
                while kind(self.get(h)) == Kind::KtWildVineBody {
                    h += vec(DOWN);
                }
                let head = self.get(h);
                if kind(head) != Kind::KtWildVine || on(head, "sheared") {
                    return Some(false);
                }
                let q = h + vec(DOWN);
                if kind(id) == Kind::KtWildVine && (q.y < 0 || self.get(q) != AIR) {
                    return Some(false);
                }
                if q.y >= 0 && self.get(q) == AIR {
                    self.set(q, set_num(head, "age", (num(head, "age") + 1).min(25)));
                }
                true
            }
            _ => return None,
        })
    }

    /// 藤架、葡萄藤架、葡萄、野葡萄藤的右键。
    pub(crate) fn use_kt_plant(&mut self, p: IVec3, id: BlockId, h: &mut Hand) -> Did {
        let held = h.held.map_or("", |s| s.name());
        match kind(id) {
            Kind::KtTrellis => {
                // 打蜡（蜜脾）/ 去蜡（斧子，不掉耐久）
                let waxed = on(id, "waxed");
                if waxed && held.ends_with("_axe") {
                    self.set(p, withb(id, "waxed", false));
                    self.lv.sound(p, "item.axe.wax_off", 1.0, 1.0);
                    self.lv.puff("wax_off", p.as_dvec3() + 0.5, DVec3::splat(0.6), 15);
                    return Did::Done;
                }
                if !waxed && held == "honeycomb" {
                    self.set(p, withb(id, "waxed", true));
                    self.lv.sound(p, "item.honeycomb.wax_on", 1.0, 1.0);
                    self.lv.puff("wax_on", p.as_dvec3() + 0.5, DVec3::splat(0.6), 15);
                    return Did::Done;
                }
                if held != "grapevine" || !reg().is(id, "type", "single") {
                    return Did::Pass;
                }
                // PlantGrapeEvent：看脚下的土种哪种葡萄；都不对也算用掉了这次右键
                let under = self.get(p + vec(DOWN));
                let vine = if btag(under, "kaleidoscope_tavern:can_grow_gold_grape") {
                    "gold_grapevine_trellis"
                } else if btag(under, "kaleidoscope_tavern:can_grow_ice_grape") || tag(under, "ice") {
                    "ice_grapevine_trellis"
                } else if btag(under, "kaleidoscope_tavern:can_grow_grape") || tag(under, "dirt") {
                    "grapevine_trellis"
                } else {
                    return Did::Done;
                };
                self.set(p, withb(base(vine), "waterlogged", on(id, "waterlogged")));
                self.lv.sound(p, "item.crop.plant", 1.0, 1.0);
                h.spend();
                Did::Done
            }
            // 剪刀剪下藤，留下空藤架
            Kind::KtVineTrellis if held == "shears" => {
                let t = reg().get(id, "type").unwrap_or("single");
                self.set(p, withb(with(base("trellis"), "type", t), "waterlogged", on(id, "waterlogged")));
                if let Some(s) = Stack::named("grapevine", 1) {
                    self.pop(p, s);
                }
                h.wear();
                self.lv.sound(p, "block.beehive.shear", 1.0, 1.0);
                Did::Done
            }
            // 熟了的葡萄用剪刀剪：三串，30% 再多 1~2 串青葡萄
            Kind::KtGrape if held == "shears" && num(id, "age") >= 5 => {
                self.set(p, AIR);
                if let Some(s) = Stack::named(grape_of(id), 3) {
                    self.pop(p, s);
                }
                if self.float() < 0.3 {
                    let n = 1 + self.int(2) as u8;
                    if let Some(s) = Stack::named("green_grape", n) {
                        self.pop(p, s);
                    }
                }
                h.wear();
                self.lv.sound(p, "block.beehive.shear", 1.0, 1.0);
                Did::Done
            }
            Kind::KtWildVine if held == "shears" => {
                if !on(id, "sheared") {
                    self.set(p, withb(id, "sheared", true));
                    h.wear();
                    self.lv.sound(p, "entity.sheep.shear", 1.0, 1.0);
                }
                Did::Done
            }
            _ => Did::Pass,
        }
    }
}

// ---------------- 扔出去的瓶子：酒（ThrownPotion，酒架通电弹出来的）、燃烧瓶（ThrownMolotovEntity） ----------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thrown {
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    /// 酒（带等级）或者燃烧瓶。
    pub item: Stack,
    pub life: u32,
    /// 玩家扔的：刚出手那几刻不砸自己。
    pub mine: bool,
}

impl Thrown {
    pub fn molotov(&self) -> bool {
        self.item.name() == "molotov"
    }
}

impl crate::level::Level {
    pub fn throw_bottle(&mut self, pos: DVec3, vel: DVec3, item: Stack, mine: bool) {
        self.thrown.push(Thrown { pos, old: pos, vel, item: item.with(1).unwrap_or(item), life: 0, mine });
    }
}

impl Edits<'_> {
    pub(crate) fn tick_thrown(&mut self) {
        let mut list = std::mem::take(&mut self.lv.thrown);
        list.retain_mut(|t| self.fly_bottle(t));
        list.append(&mut self.lv.thrown);
        self.lv.thrown = list;
    }

    /// ThrowableProjectile.tick：先看这一步撞没撞上，再走、阻力 0.99、往下掉（药水 0.05，燃烧瓶 0.03）。
    fn fly_bottle(&mut self, t: &mut Thrown) -> bool {
        t.old = t.pos;
        if !self.loaded_at(t.pos.floor().as_ivec3()) {
            return true;
        }
        t.life += 1;
        let to = t.pos + t.vel;
        let block = crate::collide::cast(self, t.pos, to, |_, _| false);
        let (a, b) = (t.pos, block.as_ref().map_or(to, |h| h.point));
        let body = self.lv.bodies.iter().enumerate().find(|(i, x)| x.living && !(t.mine && *i == 0 && t.life < 5) && x.bbox.inflate(DVec3::splat(0.125)).intersects_segment(a, b)).map(|(i, _)| i);
        if body.is_some() || block.is_some() {
            let at = if body.is_some() { b } else { block.as_ref().map_or(b, |h| h.point) };
            t.pos = at;
            if let Some(h) = block.filter(|_| body.is_none()) {
                self.bottle_hit_block(h.pos, t);
            }
            self.bottle_burst(t, body);
            return false;
        }
        t.pos = to;
        t.vel *= 0.99;
        t.vel.y -= if t.molotov() { 0.03 } else { 0.05 };
        t.life < 1200
    }

    /// 砸到方块上：酒瓶类方块碎掉（BottleBlock.onProjectileHit），摆着的酒顺带溅出里面等级最高的那瓶，燃烧瓶就地再着一次。
    fn bottle_hit_block(&mut self, p: IVec3, t: &Thrown) {
        let id = self.get(p);
        match kind(id) {
            Kind::KtDrink => {
                let best = self.lv.entities.get(&p).and_then(|b| b.items.iter().flatten().max_by_key(|s| brew_level(s)).copied());
                self.set(p, AIR);
                self.lv.events.push(crate::level::Event::Broke { pos: p, id: base("glass") });
                if let Some(s) = best.filter(|s| brew_level(s) > 0) {
                    self.lv.throw_bottle(p.as_dvec3(), DVec3::ZERO, s, false);
                }
            }
            Kind::KtBottle | Kind::KtGlass | Kind::KtSignature | Kind::KtShaker => {
                if reg().block(id).name == "molotov" {
                    self.lv.throw_bottle(p.as_dvec3() + 0.5, DVec3::ZERO, Stack::named("molotov", 1).unwrap_or(t.item), false);
                }
                self.set(p, AIR);
                self.lv.events.push(crate::level::Event::Broke { pos: p, id: base("glass") });
            }
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Balloon => self.balloon_pop(p),
            _ => {}
        }
    }

    /// 碎了：酒溅一片（ThrownPotion.applySplash，客户端按离玩家多远算效果），燃烧瓶点一圈火。
    fn bottle_burst(&mut self, t: &Thrown, body: Option<usize>) {
        if !t.molotov() {
            self.lv.events.push(crate::level::Event::Splash { pos: t.pos, stack: t.item, direct: body == Some(0) });
            return;
        }
        // 半径 3 必着；外面 2 格里越远越不容易着；每列从下往上 3 格找第一格能着的
        let c = t.pos.floor().as_ivec3();
        let r = 3;
        for dx in -r..=r {
            for dz in -r..=r {
                let d2 = (dx * dx + dz * dz) as f64;
                if d2 > (r * r) as f64 {
                    let over = d2.sqrt() - r as f64;
                    if over > 2.0 || self.float() >= (1.0 - over as f32 / 2.0) * 0.6 {
                        continue;
                    }
                }
                for dy in -1..=1 {
                    let q = c + IVec3::new(dx, dy, dz);
                    if self.get(q) == AIR && self.fire_ok(q) {
                        self.ignite(q);
                        break;
                    }
                }
            }
        }
        self.lv.sound_at(t.pos, "item.firecharge.use", 2.0, 1.0);
        self.lv.sound_at(t.pos, "block.glass.break", 2.0, 1.0);
        let at = t.pos + DVec3::Y * 0.5;
        self.lv.puff("flame", at, DVec3::new(3.0, 1.0, 3.0), 30);
        self.lv.puff("smoke", at, DVec3::new(3.0, 1.0, 3.0), 20);
    }
}

// ---------------- 摆酒的架子：酒架（Holder 1 瓶）、斜酒架（3）、圆酒架（6）、酒窖柜（9）、酒柜（2）、杯架（4 个空杯） ----------------

/// BottleBlockItem：酒、空酒瓶、燃烧瓶。
pub fn bottle_item(s: &Stack) -> bool {
    s.id < world::blocks::ITEM_BASE && matches!(kind(s.id), Kind::KtDrink) || matches!(s.name(), "empty_bottle" | "molotov")
}

/// AbstractStorageBlock.getLocalX / getLocalZ：转到朝南看的坐标里。
fn local_xz(f: usize, rel: DVec3) -> (f64, f64) {
    match f {
        N => (1.0 - rel.x, rel.z),
        S => (rel.x, 1.0 - rel.z),
        E => (1.0 - rel.z, 1.0 - rel.x),
        W => (rel.z, rel.x),
        _ => (0.5, 0.5),
    }
}

impl Edits<'_> {
    /// AbstractStorageBlock.getClickedSlot；-1 = 不算点在格子上。
    fn storage_slot(&self, id: BlockId, p: IVec3, u: &Use) -> Option<usize> {
        let f = facing_of(id);
        let rel = u.point - p.as_dvec3();
        let (x, z) = local_xz(f, rel);
        Some(match kind(id) {
            Kind::KtTilted => if x < 1.0 / 3.0 { 0 } else if x < 2.0 / 3.0 { 1 } else { 2 },
            Kind::KtCircular => {
                let a = ((z - 0.5).atan2(x - 0.5).to_degrees() + 360.0) % 360.0;
                if a > 300.0 {
                    5
                } else if a > 240.0 {
                    0
                } else if a > 180.0 {
                    1
                } else if a > 120.0 {
                    2
                } else if a > 60.0 {
                    3
                } else {
                    4
                }
            }
            // 酒窖柜只认正面，九宫格
            Kind::KtCellar => {
                if u.face != f {
                    return None;
                }
                let col = (x * 3.0) as usize % 3;
                let row = 2 - (rel.y * 3.0) as usize % 3;
                col + row * 3
            }
            _ => 0,
        })
    }

    /// AbstractStorageBlock.handleUse。
    pub(crate) fn use_kt_storage(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        let Some(slot) = self.storage_slot(id, p, u) else { return Did::Pass };
        let have = self.entity(p).items.get(slot).copied().flatten();
        let Some(s) = *h.held else {
            // 空手拿出来
            let Some(t) = have else { return Did::Pass };
            self.entity(p).items[slot] = None;
            *h.held = Some(t);
            self.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
            return Did::Done;
        };
        if !bottle_item(&s) {
            h.say = Some(("message.kaleidoscope_tavern.rack.not_drink", Vec::new()));
            return Did::Done;
        }
        let list = match kind(id) {
            Kind::KtHolder => "kaleidoscope_tavern:holder_blocklist",
            Kind::KtTilted => "kaleidoscope_tavern:tilted_rack_blocklist",
            Kind::KtCircular => "kaleidoscope_tavern:circular_rack_blocklist",
            _ => "kaleidoscope_tavern:cellar_cabinet_blocklist",
        };
        if super::itag(s.id, list) {
            h.say = Some(("message.kaleidoscope_tavern.rack.irregular", Vec::new()));
            return Did::Done;
        }
        if have.is_some() {
            return Did::Pass;
        }
        self.entity(p).items[slot] = s.with(1);
        *h.held = s.with(s.count - 1);
        self.lv.sound(p, "block.stone.place", 1.0, 1.0);
        Did::Done
    }

    /// AbstractStorageBlock.neighborChanged：通上电那一下随机弹出一瓶。
    pub(crate) fn kt_storage_signal(&mut self, p: IVec3, id: BlockId) {
        let v = self.powered(p);
        if v && !on(id, "powered") {
            self.storage_pop(p, id);
        }
        if v != on(id, "powered") {
            let now = self.get(p);
            self.set(p, withb(now, "powered", v));
        }
    }

    /// IncenseBlock.neighborChanged：通电变了，开关跟着变（变了才响）。
    pub(crate) fn kt_incense_signal(&mut self, p: IVec3, id: BlockId) {
        let v = self.powered(p);
        if v == on(id, "powered") {
            return;
        }
        let mut s = id;
        if on(s, "open") != v {
            s = withb(s, "open", v);
            self.lv.sound(p, if v { "block.stone_button.click_on" } else { "block.stone_button.click_off" }, 1.0, 1.0);
        }
        self.set(p, withb(s, "powered", v));
    }

    fn storage_pop(&mut self, p: IVec3, id: BlockId) {
        let items = self.entity(p).items.clone();
        let slots: Vec<usize> = (0..items.len()).filter(|&i| items[i].is_some_and(|s| bottle_item(&s))).collect();
        if slots.is_empty() {
            return;
        }
        let slot = slots[self.int(slots.len() as i32) as usize];
        let s = items[slot].unwrap();
        let drink = kind(s.id) == Kind::KtDrink;
        if !drink && s.name() != "molotov" {
            return;
        }
        self.entity(p).items[slot] = None;
        let f = facing_of(id);
        let n = vec(f).as_dvec3();
        let o = p.as_dvec3();
        let r = self.float() as f64;
        let (at, vel) = match kind(id) {
            Kind::KtHolder => (o + DVec3::new(0.5, 0.875, 0.5) + n * 0.5, DVec3::new(n.x, 0.375, n.z) * (r + 0.5)),
            Kind::KtTilted => (o + DVec3::new(0.5, 0.875, 0.5) - n * 0.5, DVec3::new(-n.x, 0.75, -n.z) * (r + 0.5)),
            Kind::KtCircular => (o + 0.5, DVec3::new(0.0, r * 2.0 + 0.5, 0.0)),
            _ => (o + 0.5 + n * 0.5, DVec3::new(n.x, 0.1, n.z) * (r * 2.0 + 0.5)),
        };
        self.lv.throw_bottle(at, vel, s, false);
        if drink {
            self.food_sound(p, "tavern.block.holder.pop", 0.9, 1.0);
        }
    }

    /// BarCabinetBlock.useItemOn：左右两瓶；异形瓶（白兰地、佳丽酿）占整格只放左边。
    pub(crate) fn use_kt_bar_cabinet(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        let rel = u.point - p.as_dvec3();
        let mut left = match facing_of(id) {
            N => rel.x > 0.5,
            S => rel.x < 0.5,
            E => rel.z < 0.5,
            W => rel.z > 0.5,
            _ => false,
        };
        let held = *h.held;
        let be = self.entity(p);
        let single = be.data[0] != 0;
        let (l, r) = (be.items[0], be.items[1]);
        let mut odd = false;
        let bottle = held.filter(bottle_item);
        if let Some(s) = bottle {
            if single {
                return Did::Pass;
            }
            if super::itag(s.id, "kaleidoscope_tavern:bar_cabinet_irregular") {
                if l.is_some() || r.is_some() {
                    return Did::Pass;
                }
                left = true;
                odd = true;
            } else if l.is_some() && r.is_none() && left {
                left = false;
            } else if l.is_none() && r.is_some() && !left {
                left = true;
            }
        }
        if held.is_none() {
            if single {
                left = true;
                odd = true;
            } else if l.is_none() && r.is_some() && left {
                left = false;
            } else if l.is_some() && r.is_none() && !left {
                left = true;
            }
        }
        let i = if left { 0 } else { 1 };
        let done = match (held, bottle) {
            (None, _) => match self.entity(p).items[i].take() {
                Some(t) => {
                    *h.held = Some(t);
                    self.entity(p).data[0] = 0;
                    true
                }
                None => false,
            },
            (_, Some(s)) if self.entity(p).items[i].is_none() => {
                let be = self.entity(p);
                be.items[i] = s.with(1);
                be.data[0] = odd as u16;
                *h.held = s.with(s.count - 1);
                true
            }
            _ => false,
        };
        if !done {
            return Did::Pass;
        }
        let pitch = if held.is_none() { self.float() * 0.2 + 0.8 } else { self.float() * 0.2 + 0.2 };
        let vol = self.float() * 0.2 + 0.8;
        self.lv.sound(p, "block.glass.place", vol, pitch);
        Did::Done
    }

    /// GlasswareHolderBlock.useItemOn：四个角各挂一个空杯；点哪个角就是哪格（不随朝向转）。
    pub(crate) fn use_kt_glass_holder(&mut self, p: IVec3, u: &Use, h: &mut Hand) -> Did {
        if h.hotbar.is_none() {
            return Did::Pass;
        }
        let rel = u.point - p.as_dvec3();
        let slot = if rel.x > 0.5 { if rel.z > 0.5 { 3 } else { 1 } } else if rel.z > 0.5 { 2 } else { 0 };
        let have = self.entity(p).items[slot];
        match *h.held {
            Some(s) if s.name() == "empty_glassware" => {
                if have.is_some() {
                    return Did::Done;
                }
                self.entity(p).items[slot] = s.with(1);
                h.spend();
            }
            None => {
                let Some(t) = have else { return Did::Pass };
                self.entity(p).items[slot] = None;
                *h.held = Some(t);
            }
            _ => return Did::Pass,
        }
        self.lv.sound(p, "block.amethyst_block.place", 1.0, 1.0);
        Did::Done
    }

    /// 酒窖柜 / 酒柜的 position：左右挨着同朝向的同种柜子就连起来（getStateForPlacement / updateShape）。
    pub(crate) fn kt_cabinet_position(&self, id: BlockId, p: IVec3) -> BlockId {
        let f = facing_of(id);
        let same = |q: IVec3| {
            let s = self.get(q);
            reg().state(s).block == reg().state(id).block && facing_of(s) == f
        };
        let (l, r) = (same(p + vec(cw(f))), same(p + vec(ccw(f))));
        with(id, "position", match (l, r) {
            (true, true) => "middle",
            (true, false) => "right",
            (false, true) => "left",
            _ => "single",
        })
    }
}

/// ThrownPotion.applySplash 落到玩家身上：每样效果照概率抽，时长按 scale 打折，不到 1 秒的不给；回血按 scale 打折。
/// 音波、倒转、天顶这几个瞬间效果溅到身上不起作用（原模组走 applyInstantenousEffect，它们没写）。
pub fn splash(p: &mut Player, s: &Stack, scale: f64) {
    for e in drink_entries(s) {
        if p.vitals.rand() >= e.chance {
            continue;
        }
        match e.effect.as_str() {
            "instant_health" => p.vitals.heal_by((scale * (4u32 << e.amp.min(8)) as f64 + 0.5).floor() as f32),
            "shriek_attack" | "upside_down" | "zenith" => {}
            n => {
                let t = (scale * (e.seconds * 20) as f64 + 0.5) as i32;
                if t > 20
                    && let Some(x) = Effect::parse(n)
                {
                    p.affect(x, t, e.amp);
                }
            }
        }
    }
}

// ---------------- 装饰：沙发、吧台凳、桌子、吧台、人字梯、黑板、立牌、串灯、挂画、吊灯、香薰 ----------------

/// IConnectionBlock：沙发、吧台按左右、斜前方的同类连成一排或拐角。
fn conn(s: BlockId) -> &'static str {
    match reg().get(s, "connection") {
        Some("left") => "left",
        Some("right") => "right",
        Some("middle") => "middle",
        Some("left_corner") => "left_corner",
        Some("right_corner") => "right_corner",
        _ => "single",
    }
}

/// 根据四个方向连没连上定形状（IConnectionBlock.getConnectionType）。
fn conn_type(l: bool, r: bool, fl: bool, fr: bool) -> &'static str {
    if l && r {
        "middle"
    } else if fl {
        if r { "left" } else { "right_corner" }
    } else if fr {
        if l { "right" } else { "left_corner" }
    } else if l {
        "right"
    } else if r {
        "left"
    } else {
        "single"
    }
}

/// TableBlock.checkIfShouldLink。
fn table_links(s: BlockId, axis_name: &str) -> bool {
    if kind(s) != Kind::KtTable {
        return false;
    }
    if reg().is(s, "axis", axis_name) { num(s, "position") == 0 } else { true }
}

impl Edits<'_> {
    /// IConnectionBlock：facing 朝 f 的这一格现在该是什么连接。
    fn connection_at(&self, id: BlockId, p: IVec3, f: usize) -> &'static str {
        let k = kind(id);
        let same = |s: BlockId| kind(s) == k;
        let (ls, rs, fs) = (self.get(p + vec(cw(f))), self.get(p + vec(ccw(f))), self.get(p + vec(f)));
        let l = same(ls) && if facing_of(ls) == ccw(f) { matches!(conn(ls), "single" | "right" | "right_corner") } else { facing_of(ls) == f };
        let r = same(rs) && if facing_of(rs) == cw(f) { matches!(conn(rs), "single" | "left" | "left_corner") } else { facing_of(rs) == f };
        let fl = same(fs) && facing_of(fs) == cw(f) && conn(fs) != "left_corner";
        let fr = same(fs) && facing_of(fs) == ccw(f) && conn(fs) != "right_corner";
        conn_type(l, r, fl, fr)
    }

    /// TableBlock.checkEastWestState / checkNorthSouthState。
    fn table_state(&self, s: BlockId, p: IVec3, x_axis: bool) -> BlockId {
        let (other, here, a, b) = if x_axis { ("z", "x", E, W) } else { ("x", "z", S, N) };
        if reg().is(s, "axis", other) && num(s, "position") != 0 {
            return s;
        }
        let (pa, pb) = (table_links(self.get(p + vec(a)), other), table_links(self.get(p + vec(b)), other));
        let pos = match (pa, pb) {
            (true, true) => "2",
            (true, false) => "1",
            (false, true) => "3",
            _ => return with(s, "position", "0"),
        };
        with(with(s, "position", pos), "axis", here)
    }

    /// 装饰方块的 getStateForPlacement；None = 不归这里管，Some(None) = 放不下。
    pub(crate) fn kt_deco_placement(&self, id: BlockId, c: &Ctx) -> Option<Option<BlockId>> {
        let p = c.pos;
        let water = self.water_at(p);
        let wl = |s: BlockId| if reg().block(s).has("waterlogged") { withb(s, "waterlogged", water) } else { s };
        let front = opposite(c.facing());
        let up_free = p.y + 1 < world::WORLD_HEIGHT && self.replaceable(self.get(p + vec(UP)), c);
        // 点在侧面就贴那一面，点上下就朝着人
        let side = if horizontal(c.u.face) { c.u.face } else { front };
        Some(match kind(id) {
            Kind::KtSofa | Kind::KtCounter => Some(wl(with(face(id, front), "connection", self.connection_at(id, p, front)))),
            Kind::KtStool => Some(wl(face(id, front))),
            Kind::KtTable => Some(self.table_state(wl(id), p, axis(c.facing()) == 2)),
            Kind::KtLadder => up_free.then(|| wl(with(face(id, front), "half", "bottom"))),
            Kind::KtChalk => up_free.then(|| wl(with(face(id, side), "half", "bottom"))),
            Kind::KtSandwich => up_free.then(|| wl(with(with(id, "rotation", crate::place::segment(c.u.yaw)), "half", "bottom"))),
            Kind::KtLights => Some(wl(face(id, side))),
            Kind::KtPainting => {
                let (f, attach) = match c.u.face {
                    UP => (front, "floor"),
                    DOWN => (c.facing(), "ceiling"),
                    d => (d, "wall"),
                };
                Some(wl(with(face(id, f), "face", attach)))
            }
            Kind::KtLamp => (p.y > 1 && self.replaceable(self.get(p + vec(DOWN)), c)).then(|| with(face(id, c.facing()), "half", "upper")),
            Kind::KtIncense => {
                let sig = self.powered(p);
                Some(withb(withb(face(id, front), "open", sig), "powered", sig))
            }
            _ => return self.bc_placement(id, c),
        })
    }

    /// 装饰方块的 setPlacedBy：两格高的放另一半，黑板看能不能和旁边的拼成大的。
    pub(crate) fn kt_deco_placed(&mut self, p: IVec3, state: BlockId) {
        match kind(state) {
            Kind::KtLadder => {
                let s = withb(with(state, "half", "top"), "waterlogged", self.water_at(p + vec(UP)));
                self.set(p + vec(UP), s);
            }
            Kind::KtSandwich => {
                let s = withb(with(state, "half", "top"), "waterlogged", self.water_at(p + vec(UP)));
                self.set(p + vec(UP), s);
                self.entity(p).sign.get_or_insert_with(board);
            }
            Kind::KtLamp => self.set(p + vec(DOWN), with(state, "half", "lower")),
            Kind::KtChalk => self.chalk_placed(p, state),
            // BarStoolBlockEntity：凳面是方块实体画的
            Kind::KtStool => {
                self.entity(p);
            }
            _ => {}
        }
    }

    /// ChalkboardBlock.setPlacedBy：不潜行时，左右凑够三块空白的小黑板就拼成一块大的（字记在中间那块）。
    fn chalk_placed(&mut self, p: IVec3, state: BlockId) {
        let f = facing_of(state);
        let fits = |e: &Self, q: IVec3| {
            let s = e.get(q);
            kind(s) == Kind::KtChalk && reg().is(s, "half", "bottom") && reg().is(s, "position", "single") && facing_of(s) == f && e.lv.entities.get(&q).and_then(|b| b.sign.as_ref()).is_none_or(|t| t.text[0][0].trim().is_empty())
        };
        if !self.placer_shift {
            let (l1, r1) = (p + vec(cw(f)), p + vec(ccw(f)));
            let (l2, r2) = (l1 + vec(cw(f)), r1 + vec(ccw(f)));
            let set = [(l1, l2, [(p, "right"), (l1, "middle"), (l2, "left")]), (l1, r1, [(p, "middle"), (l1, "left"), (r1, "right")]), (r1, r2, [(p, "left"), (r1, "middle"), (r2, "right")])];
            for (a, b, parts) in set {
                if fits(self, a) && fits(self, b) {
                    for (q, pos) in parts {
                        let s = withb(with(self.get(q), "position", pos), "waterlogged", self.water_at(q));
                        self.set(q, with(s, "half", "bottom"));
                        self.set(q + vec(UP), with(s, "half", "top"));
                        self.lv.entities.remove(&q);
                    }
                    let mid = parts.iter().find(|x| x.1 == "middle").unwrap().0;
                    self.entity(mid).sign = Some(board());
                    return;
                }
            }
        }
        let s = withb(with(state, "half", "top"), "waterlogged", self.water_at(p));
        self.set(p + vec(UP), s);
        self.entity(p).sign = Some(board());
    }

    /// 黑板拆一格，整块（小的两格、大的六格）都拆，只有下面一排掉东西（ChalkboardBlock.handleRemove）。
    pub(crate) fn kt_chalk_remove(&mut self, p: IVec3, id: BlockId, drop: bool) {
        let f = facing_of(id);
        let top = reg().is(id, "half", "top");
        let base = if top { p + vec(DOWN) } else { p };
        let origin = match reg().get(id, "position") {
            Some("left") => base + vec(ccw(f)),
            Some("right") => base + vec(cw(f)),
            _ => base,
        };
        let single = reg().is(id, "position", "single");
        let side = if axis(f) == 2 { E } else { S };
        for k in if single { 0..1 } else { -1..2 } {
            for y in 0..2 {
                let q = origin + vec(side) * k + IVec3::Y * y;
                let s = self.get(q);
                if kind(s) == Kind::KtChalk {
                    self.destroy(q, s, None, y == 0 && drop);
                }
            }
        }
    }

    /// 黑板、立牌上的字在哪个方块实体里（ChalkboardBlock / SandwichBoardBlock.useItemOn 找的那格）。
    pub fn text_block(&self, p: IVec3, id: BlockId) -> IVec3 {
        let f = facing_of(id);
        let base = if reg().is(id, "half", "top") { p + vec(DOWN) } else { p };
        if kind(id) != Kind::KtChalk {
            return base;
        }
        match reg().get(id, "position") {
            Some("left") => base + vec(ccw(f)),
            Some("right") => base + vec(cw(f)),
            _ => base,
        }
    }

    /// 装饰方块的 updateShape；None = 不归这里管。
    pub(crate) fn kt_deco_shape(&self, id: BlockId, p: IVec3, d: usize, n: BlockId) -> Option<BlockId> {
        Some(match kind(id) {
            // IConnectionBlock.updateShape：左右或前面变了才重算；拐角那边的变化不管
            Kind::KtSofa | Kind::KtCounter => {
                let f = facing_of(id);
                if !(axis(d) == axis(cw(f)) || d == f) {
                    return None;
                }
                let c = conn(id);
                if c == "left_corner" && d == cw(f) || c == "right_corner" && d == ccw(f) {
                    return None;
                }
                with(id, "connection", self.connection_at(id, p, f))
            }
            Kind::KtTable if axis(d) != 1 => self.table_state(id, p, axis(d) == 0),
            // 两格高的：另一半没了自己也没；还在就跟它的朝向
            Kind::KtLadder | Kind::KtSandwich | Kind::KtLamp => {
                let (lo, hi) = if kind(id) == Kind::KtLamp { ("lower", "upper") } else { ("bottom", "top") };
                let half = if kind(id) == Kind::KtLamp { reg().get(id, "half") } else { reg().get(id, "half") };
                let mine_low = half == Some(lo);
                if !(d == UP && mine_low || d == DOWN && half == Some(hi)) {
                    return None;
                }
                let other = if kind(id) == Kind::KtSandwich { kind(n) == Kind::KtSandwich } else { reg().state(n).block == reg().state(id).block };
                if other && reg().get(n, "half") != half {
                    let k = if kind(id) == Kind::KtSandwich { "rotation" } else { "facing" };
                    with(id, k, reg().get(n, k).unwrap_or("0"))
                } else {
                    AIR
                }
            }
            _ => return self.bc_shape(id, d, n),
        })
    }

    /// 装饰方块的右键。
    pub(crate) fn use_kt_deco(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        let sit = |y: f64| Did::Sit { pos: p, at: p.as_dvec3() + DVec3::new(0.5, y, 0.5), yaw: Some(crate::furniture::yaw(facing_of(id))) };
        match kind(id) {
            // SitEntity 0.5125 / 0.875 高，乘客再 +0.1−0.0625
            Kind::KtSofa if !(u.shift && held.is_some()) => sit(0.55),
            Kind::KtStool if !(u.shift && held.is_some()) => sit(0.9125),
            // IncenseBlock.useItemOn：开关
            Kind::KtIncense => {
                let s = withb(id, "open", !on(id, "open"));
                self.set(p, s);
                self.lv.sound(p, if on(s, "open") { "block.stone_button.click_on" } else { "block.stone_button.click_off" }, 1.0, 1.0);
                Did::Done
            }
            // StringLightsBlock.useItemOn：拿染料换颜色
            Kind::KtLights => {
                let Some(color) = name.strip_suffix("_dye") else { return Did::Pass };
                let to = format!("string_lights_{color}");
                if reg().block(id).name == to {
                    return Did::Pass;
                }
                let Some(b) = reg().default_of(&to) else { return Did::Pass };
                self.set(p, withb(face(b, facing_of(id)), "waterlogged", on(id, "waterlogged")));
                self.lv.sound(p, "item.dye.use", 1.0, 1.0);
                self.lv.events.push(crate::level::Event::Broke { pos: p, id });
                h.spend();
                Did::Done
            }
            Kind::KtSandwich => {
                let at = self.text_block(p, id);
                if let Some(to) = sandwich_for(name).filter(|t| *t != reg().block(id).name)
                    && let Some(b) = reg().default_of(to)
                {
                    // 换成另一种花的立牌，字留着
                    let sign = self.lv.entities.get(&at).and_then(|b| b.sign.clone());
                    let s = withb(with(with(b, "rotation", reg().get(id, "rotation").unwrap_or("0")), "half", "bottom"), "waterlogged", on(id, "waterlogged"));
                    self.set(at, s);
                    self.set(at + vec(UP), with(s, "half", "top"));
                    self.entity(at).sign = sign.or_else(|| Some(board()));
                    self.lv.sound(p, "block.grass.place", 1.0, 1.0);
                    h.spend();
                    return Did::Done;
                }
                self.text_use(at, h)
            }
            Kind::KtChalk => {
                let at = self.text_block(p, id);
                self.text_use(at, h)
            }
            _ => Did::Pass,
        }
    }

    /// TextBlockEntity.onItemUse：上了蜡就不能改；染料换色、荧光墨囊发光、墨囊取消、蜜脾上蜡；别的打开写字界面。
    fn text_use(&mut self, at: IVec3, h: &mut Hand) -> Did {
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        let sign = self.entity(at).sign.get_or_insert_with(board);
        if sign.waxed {
            self.lv.sound(at, "block.sign.waxed_interact_fail", 1.0, 1.0);
            return Did::Pass;
        }
        let dye = name.strip_suffix("_dye").and_then(|c| crate::uses::DYES.iter().position(|d| *d == c)).map(|c| c as u8);
        let sound = match name {
            _ if dye.is_some_and(|c| c != sign.color[0]) => {
                sign.color[0] = dye.unwrap();
                "item.dye.use"
            }
            "glow_ink_sac" if !sign.glow[0] => {
                sign.glow[0] = true;
                "item.glow_ink_sac.use"
            }
            "ink_sac" if sign.glow[0] => {
                sign.glow[0] = false;
                "item.ink_sac.use"
            }
            "honeycomb" => {
                sign.waxed = true;
                self.lv.puff("wax_on", at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), DVec3::new(0.5, 0.2, 0.5), 10);
                "item.honeycomb.wax_on"
            }
            _ => return Did::Open(crate::uses::Menu::Text(at)),
        };
        self.lv.sound(at, sound, 1.0, 1.0);
        h.spend();
        Did::Done
    }
}

/// 新黑板、立牌：白字（TextBlockEntity 默认 WHITE）。
fn board() -> Box<crate::level::Sign> {
    Box::new(crate::level::Sign { color: [0; 2], ..Default::default() })
}

/// 黑板、立牌上写的字和对齐（0 左 1 中 2 右；存在告示牌的第一面：第 0 行字、第 1 行对齐）。
pub fn text_of(s: &crate::level::Sign) -> (&str, u8) {
    (s.text[0][0].as_str(), s.text[0][1].parse().unwrap_or(1))
}

/// 最多写几个字（ChalkboardBlockEntity：大 1500 小 350；SandwichBlockEntity 320）。
pub fn text_max(id: BlockId) -> usize {
    match kind(id) {
        Kind::KtChalk if reg().is(id, "position", "middle") => 1500,
        Kind::KtChalk => 350,
        _ => 320,
    }
}

impl Edits<'_> {
    /// TextUpdateC2SMessage：上了蜡、离得太远（8 格）就不改。
    pub fn write_text(&mut self, at: IVec3, text: &str, align: u8, player: DVec3) {
        if !matches!(kind(self.get(at)), Kind::KtChalk | Kind::KtSandwich) || player.distance_squared(at.as_dvec3()) > 64.0 {
            return;
        }
        let max = text_max(self.get(at));
        let sign = self.entity(at).sign.get_or_insert_with(board);
        if sign.waxed {
            return;
        }
        sign.text[0][0] = text.chars().take(max).collect();
        sign.text[0][1] = align.min(2).to_string();
    }
}

/// SandwichBoardBlock 的 TRANSFORM_MAP：拿这种花点立牌就换成这种。
fn sandwich_for(item: &str) -> Option<&'static str> {
    Some(match item {
        "short_grass" => "grass_sandwich_board",
        "allium" => "allium_sandwich_board",
        "azure_bluet" | "oxeye_daisy" | "lily_of_the_valley" => "azure_bluet_sandwich_board",
        "cornflower" => "cornflower_sandwich_board",
        "blue_orchid" => "orchid_sandwich_board",
        "peony" | "lilac" => "peony_sandwich_board",
        "pink_petals" => "pink_petals_sandwich_board",
        "pitcher_plant" => "pitcher_plant_sandwich_board",
        "poppy" | "rose_bush" => "poppy_sandwich_board",
        "sunflower" | "dandelion" => "sunflower_sandwich_board",
        "torchflower" => "torchflower_sandwich_board",
        "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip" => "tulip_sandwich_board",
        "wither_rose" => "wither_rose_sandwich_board",
        _ => return None,
    })
}
