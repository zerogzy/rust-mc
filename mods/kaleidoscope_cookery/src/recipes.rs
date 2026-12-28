//! 各台厨具的配方，从 `data/<命名空间>/recipe/` 读，别的模组也能加。

use modapi::{BlockId, Ids, Recipe, RecipeCx, RecipeType, Registrar, Slot, Stack, rules};
use serde_json::Value;
use std::sync::OnceLock;

/// 一条配方；每种厨具只用其中几项。
pub struct Cook {
    /// 每格要的，次序不管。
    pub ins: Vec<Ids>,
    /// 成品；砧板可以有几样。
    pub outs: Vec<Stack>,
    /// 盛在什么里；空 = 没写，`[]` = 写明了不用。
    pub carrier: Option<Option<BlockId>>,
    /// 做几刻。
    pub time: Option<u16>,
    /// 炒锅翻几下、砧板切几刀。
    pub count: Option<u16>,
    /// 汤底、茶壶里的水、竹筛的晒 / 泡。
    pub base: Option<String>,
    /// 砧板上画的模型。
    pub model: Option<String>,
    /// 汤炖好以后冒的泡、汤面的贴图。
    pub bubble: Option<u32>,
    pub cooking_texture: Option<String>,
    pub finished_texture: Option<String>,
}

impl Cook {
    pub fn out(&self) -> Slot {
        self.outs.first().copied()
    }

    /// 只有一样料的配方：对不对得上。
    fn takes(&self, id: BlockId) -> bool {
        self.ins.first().is_some_and(|i| i.contains(&id))
    }

    fn fits(&self, have: &[BlockId]) -> bool {
        self.ins.len() == have.len() && assign(&self.ins, have, &mut vec![false; have.len()])
    }
}

impl Recipe for Cook {
    fn matches(&self, input: &[Slot]) -> bool {
        self.fits(&input.iter().flatten().map(|s| s.id).collect::<Vec<_>>())
    }

    fn assemble(&self, _: &[Slot]) -> Slot {
        self.out()
    }
}

/// 每样材料都能分到不同的一格（`RecipeMatcher.findMatches`）。
fn assign(ins: &[Ids], have: &[BlockId], used: &mut [bool]) -> bool {
    let Some((first, rest)) = ins.split_first() else { return true };
    (0..have.len()).any(|i| {
        if used[i] || !first.contains(&have[i]) {
            return false;
        }
        used[i] = true;
        let ok = assign(rest, have, used);
        used[i] = false;
        ok
    })
}

/// 有配方的厨具，名字就是配方类型。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pot,
    /// 炒锅、汤锅的自由配方：同样的料算一份。
    FlexPot,
    Stockpot,
    FlexStockpot,
    Millstone,
    Tray,
    Board,
    Teapot,
    RiceBowl,
    Steamer,
}

const TOOLS: [(Tool, &str); 10] = [
    (Tool::Pot, "pot"),
    (Tool::FlexPot, "flex_pot"),
    (Tool::Stockpot, "stockpot"),
    (Tool::FlexStockpot, "flex_stockpot"),
    (Tool::Millstone, "millstone"),
    (Tool::Tray, "bamboo_tray"),
    (Tool::Board, "chopping_board"),
    (Tool::Teapot, "teapot"),
    (Tool::RiceBowl, "rice_bowl"),
    (Tool::Steamer, "steamer"),
];

static TYPES: OnceLock<Vec<RecipeType<Cook>>> = OnceLock::new();

/// 一种厨具的全部配方，次序固定。
pub fn all(tool: Tool) -> impl Iterator<Item = &'static Cook> {
    TYPES.get().into_iter().flat_map(move |t| rules().recipes(t[tool as usize])).map(|h| &h.value)
}

/// 只有一样料的配方里第一条对得上的。
pub fn single(tool: Tool, id: BlockId) -> Option<&'static Cook> {
    all(tool).find(|r| r.takes(id))
}

/// 同样的料只留一份。
pub fn distinct(ids: &[BlockId]) -> Vec<BlockId> {
    let mut seen = Vec::new();
    for &i in ids {
        if !seen.contains(&i) {
            seen.push(i);
        }
    }
    seen
}

/// 炒锅：先找固定配方（料一样不多一样不少），再找自由配方。
pub fn pot(have: &[BlockId]) -> Option<&'static Cook> {
    let few = distinct(have);
    all(Tool::Pot).find(|r| r.fits(have)).or_else(|| all(Tool::FlexPot).find(|r| r.fits(&few)))
}

const WATER: &str = "minecraft:water";

/// 汤锅：汤底也要对。返回的编号从 1 数，先固定的后自由的。
pub fn stockpot(have: &[BlockId], base: &str) -> Option<(u16, &'static Cook)> {
    let few = distinct(have);
    let ok = |r: &Cook, have: &[BlockId]| r.base.as_deref().unwrap_or(WATER) == base && r.fits(have);
    let fixed = all(Tool::Stockpot).count();
    all(Tool::Stockpot)
        .position(|r| ok(r, have))
        .or_else(|| all(Tool::FlexStockpot).position(|r| ok(r, &few)).map(|i| i + fixed))
        .and_then(|i| Some((i as u16 + 1, stock_of(i as u16 + 1)?)))
}

/// 汤锅的第几条配方（从 1 数）。
pub fn stock_of(n: u16) -> Option<&'static Cook> {
    all(Tool::Stockpot).chain(all(Tool::FlexStockpot)).nth((n as usize).checked_sub(1)?)
}

/// 砧板的第几条配方（从 1 数）。
pub fn board_of(n: u16) -> Option<&'static Cook> {
    all(Tool::Board).nth((n as usize).checked_sub(1)?)
}

pub fn board(id: BlockId) -> Option<u16> {
    all(Tool::Board).position(|r| r.takes(id)).map(|i| i as u16 + 1)
}

/// 竹筛：晾干还是泡湿。
pub fn tray(id: BlockId, wet: bool) -> Option<&'static Cook> {
    let want = if wet { "wetting" } else { "drying" };
    all(Tool::Tray).find(|r| r.base.as_deref() == Some(want) && r.takes(id))
}

pub fn teapot(id: BlockId, fluid: &str) -> Option<&'static Cook> {
    all(Tool::Teapot).find(|r| r.base.as_deref() == Some(fluid) && r.takes(id))
}

fn parse(v: &Value, cx: &RecipeCx) -> Result<Cook, String> {
    let ins = match v.get("ingredients") {
        Some(l) => l.as_array().ok_or("ingredients 应当是一个列表")?.iter().map(|x| cx.ingredient(x)).collect::<Result<Vec<_>, _>>()?,
        None => vec![cx.ingredient(&v["ingredient"])?],
    };
    let outs = match &v["result"] {
        Value::Array(l) => l.iter().map(|x| cx.result(x)).collect::<Result<Vec<_>, _>>()?,
        x => vec![cx.result(x)?],
    };
    let carrier = match v.get("carrier") {
        None => None,
        Some(Value::Array(l)) if l.is_empty() => Some(None),
        Some(x) => Some(cx.ingredient(x)?.first().copied()),
    };
    let int = |keys: &[&str]| keys.iter().find_map(|k| v[*k].as_u64()).map(|n| n.min(u16::MAX as u64) as u16);
    let text = |keys: &[&str]| keys.iter().find_map(|k| v[*k].as_str()).map(str::to_owned);
    Ok(Cook {
        ins,
        outs,
        carrier,
        time: int(&["time", "cook_tick", "duration"]),
        count: int(&["stir_fry_count", "cut_count"]),
        base: text(&["soup_base", "tea_fluid", "subtype"]),
        model: text(&["model_id"]),
        bubble: v["finished_bubble_color"].as_u64().map(|n| n as u32),
        cooking_texture: text(&["cooking_texture"]),
        finished_texture: text(&["finished_texture"]),
    })
}

pub fn register(r: &mut Registrar) {
    let mut list = Vec::new();
    for (tool, name) in TOOLS {
        debug_assert_eq!(tool as usize, list.len());
        let ty = r.recipe_type::<Cook>(name);
        r.recipe_serializer(name, ty, parse);
        list.push(ty);
    }
    let _ = TYPES.set(list);
}
