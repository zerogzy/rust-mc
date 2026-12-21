//! 食物农业六个模组（农夫乐事、玉米乐事、森罗物语厨房 / 烧烤 / 酒馆、屠宰工艺）的方块逻辑。
//!
//! 方块、物品、外观由 tools\食物导出\导出.py 写进 food.bin；这里只管“做什么”。
//! 数据：food_rules.json 的 block_tags（模组方块标签，里面有原版方块），food_recipes.json（各台机器的配方，原料已换成咱们的物品名）。
//! 农夫乐事（含玉米乐事）在 fd.rs，森罗物语在 kc.rs。

pub mod bc;
pub mod fd;
pub mod kc;
pub mod kg;
pub mod kt;

use crate::item::{Slot, Stack};
use crate::level::Kind;
use crate::place::Edits;
use crate::rules::rules;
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

/// 是这六个模组自己的类（类链第一节带模组前缀）。
pub fn modded(class: &str) -> bool {
    let b = class.as_bytes();
    b.len() > 2 && ["Fd", "Cd", "Kc", "Kg", "Kt", "Bc"].iter().any(|m| class.starts_with(m)) && b[2].is_ascii_uppercase()
}

/// 方块在不在模组的方块标签里（farmersdelight:heat_sources……）。
pub fn btag(id: BlockId, t: &str) -> bool {
    BLOCK_TAGS.get(t).is_some_and(|s| s.contains(reg().block(id).name))
}

/// 物品在不在物品标签里。
pub fn itag(item: BlockId, t: &str) -> bool {
    rules().tag(t).contains(&item)
}

/// 拿的是刀（farmersdelight:tools/knives）。
pub fn knife(s: Slot) -> bool {
    s.is_some_and(|s| itag(s.id, "farmersdelight:tools/knives"))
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
    /// 厨锅：要盛在什么里。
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

/// 某种配方（"farmersdelight:cooking"……）。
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
        Kind::FdTomato | Kind::FdColony | Kind::FdRope | Kind::FdFeast | Kind::FdPie | Kind::FdStove | Kind::FdPot | Kind::FdSkillet | Kind::FdBoard | Kind::FdBasket | Kind::FdCabinet | Kind::KcPot | Kind::KcStove | Kind::KcOilPot | Kind::KcBasin | Kind::KcBite | Kind::KcBite2 | Kind::KcBite9 | Kind::KcStockpot | Kind::KcSteamer | Kind::KcMill
            | Kind::KcRistra | Kind::KcStool | Kind::KcBench | Kind::KcChair | Kind::KcTable | Kind::KcPlate | Kind::KcStack | Kind::KcCup | Kind::KcTeacup | Kind::KcMilkTea
            | Kind::KcBoard | Kind::KcTray | Kind::KcFruit | Kind::KcRacks | Kind::KcSpit | Kind::KcTeapot | Kind::KcTrash | Kind::KcBanner | Kind::KcRecipe | Kind::KgGrill | Kind::KgBottle | Kind::KgPlate | Kind::KgRecipe | Kind::KgRack
            | Kind::KgPress | Kind::KgVat | Kind::KtDrink | Kind::KtBottle | Kind::KtGlass | Kind::KtBarrel | Kind::KtTub | Kind::KtTap | Kind::KtSignature | Kind::KtShaker
            | Kind::KtTrellis | Kind::KtVineTrellis | Kind::KtGrape | Kind::KtWildVine | Kind::KtHolder | Kind::KtTilted | Kind::KtCircular | Kind::KtCellar | Kind::KtBarCab | Kind::KtGlassHolder
            | Kind::KtSofa | Kind::KtStool | Kind::KtChalk | Kind::KtSandwich | Kind::KtLights | Kind::KtIncense
            | Kind::BcHook | Kind::BcBlock | Kind::BcGrinder
    )
}

/// 有几格东西。
pub(crate) fn slots(k: Kind) -> usize {
    match k {
        Kind::FdPot => 9,
        Kind::FdStove => 6,
        Kind::FdBasket | Kind::FdCabinet => 27,
        Kind::FdSkillet | Kind::FdBoard => 1,
        Kind::KcPot => 10,
        Kind::BcHook | Kind::BcBlock => 1,
        Kind::BcGrinder => 3,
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
        // 森罗酒馆：一块酒最多 4 瓶；酒桶 4 格原料 + 产物；压榨桶一格
        Kind::KtDrink => 4,
        Kind::KtSignature => 3,
        Kind::KtShaker | Kind::KtGlassHolder => 4,
        Kind::KtHolder => 1,
        Kind::KtTilted => 3,
        Kind::KtCircular => 6,
        Kind::KtCellar => 9,
        Kind::KtBarCab => 2,
        Kind::KtBarrel => 5,
        Kind::KtTub => 1,
        _ => 0,
    }
}

/// 每刻要动的。
pub(crate) fn ticks(k: Kind) -> bool {
    matches!(k, Kind::FdStove | Kind::FdPot | Kind::FdSkillet | Kind::FdBasket | Kind::KcPot | Kind::KcStockpot | Kind::KcSteamer | Kind::KcMill | Kind::KcTray | Kind::KcSpit | Kind::KcTeapot | Kind::KgGrill | Kind::KgPress | Kind::KtBarrel | Kind::KtTap)
}

impl Edits<'_> {
    /// 食物模组的声音（键在 food_sounds.json 里：fd.block.……）。
    pub(crate) fn food_sound(&mut self, p: IVec3, name: &str, volume: f32, pitch: f32) {
        self.lv.sound(p, name.to_string(), volume, pitch);
    }

    pub(crate) fn tick_food(&mut self, p: IVec3, id: BlockId, k: Kind) {
        match k {
            Kind::FdStove => self.tick_fd_stove(p, id),
            Kind::FdPot => self.tick_fd_pot(p),
            Kind::FdSkillet => self.tick_fd_skillet(p, id),
            Kind::FdBasket => self.tick_fd_basket(p, id),
            Kind::KcPot => self.tick_kc_pot(p, id),
            Kind::KcStockpot => self.tick_kc_stockpot(p, id),
            Kind::KcSteamer => self.tick_kc_steamer(p, id),
            Kind::KcMill => self.tick_kc_mill(p, id),
            Kind::KcTray => self.tick_kc_tray(p),
            Kind::KcSpit => self.tick_kc_spit(p, id),
            Kind::KcTeapot => self.tick_kc_teapot(p),
            Kind::KgGrill => self.tick_kg_grill(p, id),
            Kind::KgPress => self.tick_kg_press(p, id),
            Kind::KtBarrel if reg().is(id, "layer", "floor") && crate::place::num(id, "index") == 4 => self.tick_kt_barrel(p),
            Kind::KtTap => self.tick_kt_tap(p, id),
            _ => {}
        }
    }
}
