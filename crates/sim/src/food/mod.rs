//! 森罗物语厨房、烧烤的方块逻辑。
//!
//! 方块、物品、外观由 tools\食物导出\导出.py 写进 food.bin；这里只管“做什么”。
//! 数据：food_rules.json 的 block_tags（模组方块标签，里面有原版方块），food_recipes.json（各台机器的配方，原料已换成咱们的物品名）。
//! 厨房在 kc.rs，烧烤在 kg.rs。

pub mod home;
pub mod kc;
pub mod kg;

use crate::item::{Slot, Stack};
use crate::level::{Kind, kind};
use crate::place::{Edits, Use, num};
use crate::rules::rules;
use crate::uses::{Did, Hand};
use glam::IVec3;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

/// 模组方块标签：标签 → 方块名。
static BLOCK_TAGS: LazyLock<HashMap<String, HashSet<&'static str>>> = LazyLock::new(|| {
    let j: Value = serde_json::from_str(include_str!("../../data/food_rules.json")).expect("food_rules.json 坏了");
    let r = reg();
    j["block_tags"]
        .as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| (k.clone(), v.as_array().into_iter().flatten().filter_map(|n| r.find(n.as_str()?).map(|b| b.name)).collect()))
                .collect()
        })
        .unwrap_or_default()
});

/// 是这两个模组自己的类（类链第一节带模组前缀）。
pub fn modded(class: &str) -> bool {
    let b = class.as_bytes();
    b.len() > 2 && ["Kc", "Kg"].iter().any(|m| class.starts_with(m)) && b[2].is_ascii_uppercase()
}

/// 方块在不在模组的方块标签里（kaleidoscope_cookery:rice_plantable……）；别的模组往里加的也算。
pub fn btag(id: BlockId, t: &str) -> bool {
    BLOCK_TAGS.get(t).is_some_and(|s| s.contains(reg().block(id).name)) || reg().tag(id, t)
}

/// 物品在不在物品标签里。
pub fn itag(item: BlockId, t: &str) -> bool {
    rules().tag(t).contains(&item)
}

/// 一条模组配方。
pub struct Recipe {
    /// 每样原料能用哪些物品（不分顺序）。
    pub ins: Vec<Vec<BlockId>>,
    pub out: Option<Stack>,
    /// 砧板：几样产物，各有几成机会。
    pub outs: Vec<(Stack, f32)>,
    /// 砧板：能用的工具。
    pub tools: Vec<BlockId>,
    /// 要盛在什么里。
    pub container: Option<BlockId>,
    pub raw: Value,
}

impl Recipe {
    pub fn int(&self, key: &str, or: u32) -> u32 {
        self.raw[key].as_u64().map_or(or, |v| v as u32)
    }
}

fn item(n: &Value) -> Option<BlockId> {
    reg().item(n.as_str()?)
}

fn stack(v: &Value) -> Option<Stack> {
    Some(Stack::new(item(&v[0])?, v[1].as_u64().unwrap_or(1) as u8))
}

static RECIPES: LazyLock<HashMap<String, Vec<Recipe>>> = LazyLock::new(|| {
    let j: Value = serde_json::from_str(include_str!("../../data/food_recipes.json")).expect("food_recipes.json 坏了");
    let list = |v: &Value| -> Vec<BlockId> { v.as_array().into_iter().flatten().filter_map(item).collect() };
    let mut out = HashMap::new();
    for (t, l) in j.as_object().unwrap() {
        let v = l
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                let mut ins: Vec<Vec<BlockId>> = r["ingredients"].as_array().into_iter().flatten().map(list).collect();
                if r["ingredient"].is_array() {
                    ins.push(list(&r["ingredient"]));
                }
                let res = &r["result"];
                let (out, outs) = if res.get(0).is_some_and(|x| x.is_string()) {
                    (stack(res), Vec::new())
                } else {
                    (None, res.as_array().into_iter().flatten().filter_map(|x| Some((stack(x)?, x[2].as_f64().unwrap_or(1.0) as f32))).collect())
                };
                Recipe { ins, out, outs, tools: list(&r["tools"]), container: r["container"].as_str().and_then(|n| reg().item(n)), raw: r.clone() }
            })
            .collect();
        out.insert(t.clone(), v);
    }
    out
});

/// 某种配方（"kaleidoscope_cookery:pot"……）。
pub fn recipes(t: &str) -> &'static [Recipe] {
    RECIPES.get(t).map_or(&[], |v| v)
}

/// 不分顺序的配方对不对得上：每格东西各配一样原料，一个不多一个不少（RecipeMatcher.findMatches）。
pub fn matches(ins: &[Vec<BlockId>], have: &[BlockId]) -> bool {
    fn go(ins: &[Vec<BlockId>], have: &[BlockId], used: &mut [bool]) -> bool {
        let Some((first, rest)) = ins.split_first() else { return true };
        for i in 0..have.len() {
            if !used[i] && first.contains(&have[i]) {
                used[i] = true;
                if go(rest, have, used) {
                    return true;
                }
                used[i] = false;
            }
        }
        false
    }
    ins.len() == have.len() && go(ins, have, &mut vec![false; have.len()])
}

/// 右键交给 food 处理的方块。
pub(crate) fn is_food(k: Kind) -> bool {
    matches!(
        k,
        Kind::KcPot | Kind::KcStove | Kind::KcOilPot | Kind::KcBasin | Kind::KcBite | Kind::KcBite2 | Kind::KcBite9 | Kind::KcStockpot | Kind::KcSteamer | Kind::KcMill
            | Kind::KcRistra | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTable | Kind::KcPlate | Kind::KcStack | Kind::KcCup | Kind::KcTeacup | Kind::KcMilkTea
            | Kind::KcBoard | Kind::KcTray | Kind::KcFruit | Kind::KcRacks | Kind::KcSpit | Kind::KcTeapot | Kind::KcTrash | Kind::KcBanner | Kind::KcRecipe | Kind::KgGrill | Kind::KgBottle | Kind::KgPlate | Kind::KgRecipe | Kind::KgRack
            | Kind::KgPress | Kind::KgVat
    )
}

/// 有几格东西。
pub(crate) fn slots(k: Kind) -> usize {
    match k {
        Kind::KcPot => 10,
        Kind::KcStockpot => 11,
        Kind::KcSteamer => 8,
        Kind::KcMill => 5,
        // 椅子：地毯；桌子：摆的 4 样 + 地毯
        Kind::KcChair => 1,
        Kind::KcTable => 5,
        Kind::KcBoard => 1,
        Kind::KcTray => 4,
        Kind::KcFruit => 8,
        // 厨具架左右两件；烤肉架：生的、熟的
        Kind::KcRacks | Kind::KcSpit => 2,
        Kind::KcTeapot => kc::TEAPOT_SLOTS,
        Kind::KcTrash => 3,
        Kind::KcRecipe => 1,
        Kind::KgGrill => 3,
        Kind::KgBottle => 4,
        Kind::KgPlate => 5,
        Kind::KgRecipe => 1,
        // 九个仓位 + 每格的过滤
        Kind::KgRack => 2 * kg::RACK,
        _ => 0,
    }
}

/// 每刻要动的。
pub(crate) fn ticks(k: Kind) -> bool {
    matches!(k, Kind::KcPot | Kind::KcStockpot | Kind::KcSteamer | Kind::KcMill | Kind::KcTray | Kind::KcSpit | Kind::KcTeapot | Kind::KgGrill | Kind::KgPress)
}

impl Edits<'_> {
    /// 食物模组的声音（键在 food_sounds.json 里：cookery.block.……）。
    pub(crate) fn food_sound(&mut self, p: IVec3, name: &str, volume: f32, pitch: f32) {
        self.lv.sound(p, name.to_string(), volume, pitch);
    }

    /// 右键食物模组的方块。
    pub(crate) fn use_food(&mut self, p: IVec3, id: BlockId, u: &Use, h: &mut Hand) -> Did {
        match kind(id) {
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
            Kind::KgRecipe => self.use_kg_recipe(p, h),
            // AdvancedRackBlock.useItemOn / useWithoutItem：拿什么都是打开设置界面
            Kind::KgRack => Did::Open(crate::uses::Menu::Device(p)),
            Kind::KcRistra | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTable | Kind::KcPlate | Kind::KcStack | Kind::KcCup | Kind::KcTeacup | Kind::KcMilkTea => self.use_kc_deco(p, id, u, h),
            Kind::KcBite | Kind::KcBite2 | Kind::KcBite9 => self.eat_kc_bite(p, id, h),
            _ => Did::Pass,
        }
    }

    pub(crate) fn tick_food(&mut self, p: IVec3, id: BlockId, k: Kind) {
        match k {
            Kind::KcPot => self.tick_kc_pot(p, id),
            Kind::KcStockpot => self.tick_kc_stockpot(p, id),
            Kind::KcSteamer => self.tick_kc_steamer(p, id),
            Kind::KcMill => self.tick_kc_mill(p, id),
            Kind::KcTray => self.tick_kc_tray(p),
            Kind::KcSpit => self.tick_kc_spit(p, id),
            Kind::KcTeapot => self.tick_kc_teapot(p),
            Kind::KgGrill => self.tick_kg_grill(p, id),
            Kind::KgPress => self.tick_kg_press(p, id),
            _ => {}
        }
    }
}

/// 战利品表以外的掉落。
pub(crate) fn extra_drops(id: BlockId, tool: Slot, random: &mut dyn FnMut() -> f64, out: &mut Vec<Stack>) {
    // EnamelBasinBlock.getDrops：盆里的油一起掉
    if kind(id) == Kind::KcBasin && num(id, "oil_count") > 0 {
        out.extend(Stack::named("oil", num(id, "oil_count") as u8));
    }
    kc::deco_drops(id, out);
    // 沉浸工程 hemp_from_grass / hemp_from_tall_grass：不用剪刀打草一成掉大麻种子
    if matches!(reg().block(id).name, "short_grass" | "tall_grass") && !tool.is_some_and(|s| itag(s.id, "c:tools/shear") || s.name() == "shears") && random() < 0.1 {
        out.extend(Stack::named("seed", 1));
    }
}
