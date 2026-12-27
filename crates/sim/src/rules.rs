//! 配方、掉落表、燃料、堆肥、工具。数据在 data/rules.json（tools/方块导出/rules.py 从 jar 里压出来的）。

use crate::item::{Slot, Stack};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

pub type Ids = Box<[BlockId]>;

struct Shaped {
    w: usize,
    h: usize,
    /// 空 = 这格必须空着。
    key: Vec<Ids>,
    out: Stack,
    /// 精妙背包的升级配方：中间那个背包 / 升级卡的内容、颜色、设置跟着走（backpack_upgrade、upgrade_next_tier）。
    keep: bool,
}

struct Loose {
    items: Vec<Ids>,
    out: Stack,
}

/// 配方书里的一条。
pub struct Recipe {
    /// 有形状的宽高；0 = 随便放（或者熔炉）。
    pub w: usize,
    pub h: usize,
    pub key: Vec<Ids>,
    pub out: Stack,
    /// 烧多少刻；0 = 合成。
    pub cook: u16,
    /// building / redstone / equipment / food / blocks / misc。
    pub page: String,
    pub group: String,
    /// 只归这种炉子（方块短名 `furnace`、`blast_furnace`、`smoker`）的烧炼配方：模组 jar 的（mod-recipes-loot design.md D2）。
    /// 合成的、原版和老模块烧的是 `None`（按 [`Rules::smelt_in`] 分炉子）。
    pub station: Option<&'static str>,
}

pub struct Rules {
    /// 配方书：合成的在前，烧的在后。
    pub book: Vec<Recipe>,
    shaped: Vec<Shaped>,
    loose: Vec<Loose>,
    /// 潜影盒染色：内容物跟着走。
    transmute: Vec<(Ids, Ids, BlockId)>,
    smelt: HashMap<BlockId, (BlockId, u16)>,
    campfire: HashMap<BlockId, (BlockId, u16)>,
    cut: HashMap<BlockId, Vec<Stack>>,
    fuel: HashMap<BlockId, u16>,
    compost: HashMap<BlockId, u8>,
    remain: HashMap<BlockId, BlockId>,
    tags: HashMap<String, Vec<BlockId>>,
    loot: HashMap<String, Value>,
    /// 重制版家具：烤箱、冷冻室……（名字, 放进去的）→ (出来的, 多久)；砧板切、叠；工作站。
    bake: HashMap<(&'static str, BlockId), (Stack, u16)>,
    slice: HashMap<BlockId, Stack>,
    pub combine: Vec<(Vec<Ids>, Stack)>,
    pub workbench: Vec<Bench>,
    /// 斧头右键：方块名 → (变成, 声音)。
    pub(crate) axe: HashMap<String, (String, String)>,
    /// 模组 jar 的烧炼配方：（炉子的方块短名，物品）→（产出，刻数）（mod-recipes-loot design.md D2）。
    jar_cook: HashMap<(&'static str, BlockId), (Stack, u16)>,
    /// 模组登记的配方类型的配方。
    pub(crate) custom: crate::recipes::Custom,
    /// 模组 jar 的战利品表和全局修改器。
    pub(crate) jar_loot: crate::loot::JarLoot,
}

/// 工作站的一条配方。
pub struct Bench {
    pub need: Vec<(Ids, u8)>,
    pub out: Stack,
}

/// 一种东西放进去、过一会儿变样的机器。
pub const BAKES: [&str; 5] = ["oven", "freeze", "fry", "microwave", "toast"];

static RULES: LazyLock<Rules> = LazyLock::new(|| build(modjar::get()));

pub(crate) mod jar;

/// 用模组 jar 表 `jars` 建规则表：原版和老模块的规则，加上 jar 里 `data/<ns>/recipe/` 的 `crafting_shaped`、
/// `crafting_shapeless`、切石、烧炼、模组登记的类型的配方，`data/<ns>/loot_table/` 的战利品表和 `loot_modifiers/` 的全局修改器，
/// `data/<ns>/tags/item/` 的物品标签（design.md D9，mod-recipes-loot）。没有机器的类型的配方、不支持写法的战利品表跳过并写警告。[`rules`] 用全局的 `modjar::get()` 建一次。
pub fn build(jars: &modjar::Jars) -> Rules {
    build_with(jars, &crate::hooks::installed_data())
}

/// 同 [`build`]，模组登记的配方类型和战利品修改器用给的 `types`（`Hooks::data_types`），不用全局装上的
/// （mod-recipes-loot design.md D1）。
pub fn build_with(jars: &modjar::Jars, types: &crate::hooks::DataTypes) -> Rules {
    let mut j = base();
    let extra = jar::merge(&mut j, jars, types);
    let mut r = from_json(j);
    extra.add(&mut r);
    r
}

pub fn rules() -> &'static Rules {
    &RULES
}

/// 原版和老模块的规则（data/*.json 合在一起）。
fn base() -> Value {
    let mut j: Value = serde_json::from_str(include_str!("../data/rules.json")).expect("rules.json 坏了");
    // 动物模组、农夫琐事、枪械带来的接在原版后面；老模组（world::old）没装的只要标签，别的文件里可能用到
    use world::old::{FOOD, TECH, any};
    let files: [(&[&str], &str); 7] = [
        // 这份里还有后来补的原版配方（指南针、时钟、烟花……），总要；动物模组、农夫琐事2 没装时它们的由 `drop_missing` 去掉
        (&["minecraft"], include_str!("../data/mob_rules.json")),
        (&["pointblank"], include_str!("../data/gun_rules.json")),
        (&["refurbished_furniture"], include_str!("../data/furniture_rules.json")),
        (&["sophisticatedbackpacks"], include_str!("../data/backpack_rules.json")),
        (&["warbornrenewed"], include_str!("../data/warborn_rules.json")),
        (FOOD, include_str!("../data/food_rules.json")),
        (TECH, include_str!("../data/tech_rules.json")),
    ];
    for (ids, more) in files {
        let on = any(ids);
        let more: Value = serde_json::from_str(more).expect("附加规则坏了");
        for (k, v) in more.as_object().unwrap().iter().filter(|(k, _)| on || *k == "tags") {
            match v {
                Value::Object(_) if j[k].is_null() => j[k] = v.clone(),
                Value::Object(m) => j[k].as_object_mut().unwrap().extend(m.iter().map(|(k, v)| (k.clone(), v.clone()))),
                _ => match &mut j[k] {
                    Value::Array(a) => a.extend(v.as_array().unwrap().iter().cloned()),
                    new => *new = v.clone(),
                },
            }
        }
    }
    j
}

/// 有老模组没装时，去掉产物或者哪样原料不在游戏里的配方。有形状的不能留着：缺的那格会变成空格。
fn drop_missing(j: &mut Value, known: &dyn Fn(&str) -> bool, any_of: &dyn Fn(&Value) -> bool) {
    fn ready(v: &Value, any_of: &dyn Fn(&Value) -> bool) -> bool {
        match v {
            Value::String(s) => s.is_empty() || any_of(v),
            Value::Array(a) => a.iter().all(|v| ready(v, any_of)),
            _ => true,
        }
    }
    // (哪一种, 产物在第几项)；前面的都是原料
    let kinds = [("shaped", 2), ("keep", 2), ("loose", 1), ("transmute", 2), ("smelt", 1), ("campfire", 1), ("cut", 1), ("slice", 1), ("combine", 1), ("workbench", 1)];
    for (k, at) in kinds.into_iter().chain(BAKES.map(|k| (k, 1))) {
        if let Value::Array(a) = &mut j[k] {
            a.retain(|v| {
                let out = v[at].as_str().unwrap_or("");
                known(out.split('#').next().unwrap_or(out)) && (0..at).all(|i| ready(&v[i], any_of))
            });
        }
    }
}

fn from_json(mut j: Value) -> Rules {
    let r = reg();
    let id = |v: &Value| r.item(v.as_str().unwrap_or(""));
    let must = |v: &Value| id(v).unwrap_or_else(|| panic!("rules.json 里的 {v} 不认识"));
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let num = |v: &Value| v.as_u64().unwrap_or(1) as u16;
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let tags: HashMap<String, Vec<BlockId>> = map(&j["tags"]).iter().map(|(k, v)| (k.clone(), list(v).iter().filter_map(id).collect())).collect();
    let ing = |v: &Value| -> Ids {
        v.as_str()
            .unwrap_or("")
            .split('|')
            .filter(|s| !s.is_empty())
            .flat_map(|s| match s.strip_prefix('#') {
                Some(t) => tags[t].clone(),
                None => r.item(s).into_iter().collect(),
            })
            .collect()
    };
    if !world::old::all_on() {
        drop_missing(&mut j, &|n| r.item(n).is_some(), &|v| !ing(v).is_empty());
    }
    // "blueprint#类别"：工程师蓝图带类别（BLUEPRINT_TYPE 组件）
    let out =|a: &Value, n: &Value| match a.as_str().and_then(|s| s.split_once('#')) {
        Some((name, cat)) if name == "blueprint" => crate::tech::workbench::blueprint(cat).map_or_else(|| panic!("没有蓝图"), |s| Stack { count: num(n) as u8, ..s }),
        _ => Stack::new(must(a), num(n) as u8),
    };
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    // 有形状的：裁掉四周的空行空列（ShapedRecipePattern.shrink），摆的时候也是裁过再比的
    let shape = |v: &Value| -> (usize, Vec<Ids>) {
        let w = num(&v[0]) as usize;
        let key: Vec<Ids> = list(&v[1]).iter().map(ing).collect();
        let full: Vec<(usize, usize)> = (0..key.len()).filter(|&i| !key[i].is_empty()).map(|i| (i % w, i / w)).collect();
        let (x0, x1) = (full.iter().map(|p| p.0).min().unwrap_or(0), full.iter().map(|p| p.0).max().unwrap_or(0));
        let (y0, y1) = (full.iter().map(|p| p.1).min().unwrap_or(0), full.iter().map(|p| p.1).max().unwrap_or(0));
        (x1 - x0 + 1, (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| y * w + x)).map(|i| key[i].clone()).collect())
    };
    let mut book = Vec::new();
    for v in list(&j["shaped"]) {
        let (w, key) = shape(&v);
        book.push(Recipe { w, h: key.len() / w, key, out: out(&v[2], &v[3]), cook: 0, page: text(&v[4]), group: text(&v[5]), station: None });
    }
    for v in list(&j["keep"]) {
        let (w, key) = shape(&v);
        book.push(Recipe { w, h: key.len() / w, key, out: out(&v[2], &v[3]), cook: 0, page: text(&v[4]), group: text(&v[5]), station: None });
    }
    for v in list(&j["loose"]) {
        book.push(Recipe { w: 0, h: 0, key: list(&v[0]).iter().map(ing).collect(), out: out(&v[1], &v[2]), cook: 0, page: text(&v[3]), group: text(&v[4]), station: None });
    }
    for v in list(&j["transmute"]) {
        book.push(Recipe { w: 0, h: 0, key: vec![ing(&v[0]), ing(&v[1])], out: Stack::new(must(&v[2]), 1), cook: 0, page: text(&v[3]), group: text(&v[4]), station: None });
    }
    for v in list(&j["smelt"]) {
        book.push(Recipe { w: 0, h: 0, key: vec![ing(&v[0])], out: Stack::new(must(&v[1]), 1), cook: num(&v[2]), page: text(&v[3]), group: text(&v[4]), station: None });
    }
    let (plain, kept) = (list(&j["shaped"]), list(&j["keep"]));
    let shaped = plain
        .iter()
        .map(|v| (v, false))
        .chain(kept.iter().map(|v| (v, true)))
        .map(|(v, keep)| {
            let (w, key) = shape(v);
            Shaped { w, h: key.len() / w, key, out: out(&v[2], &v[3]), keep }
        })
        .collect();
    let loose = list(&j["loose"]).iter().map(|v| Loose { items: list(&v[0]).iter().map(ing).collect(), out: out(&v[1], &v[2]) }).collect();
    let cook = |v: &Value| -> HashMap<BlockId, (BlockId, u16)> {
        list(v).iter().flat_map(|v| ing(&v[0]).iter().map(|&i| (i, (must(&v[1]), num(&v[2])))).collect::<Vec<_>>()).collect()
    };
    let mut cut: HashMap<BlockId, Vec<Stack>> = HashMap::new();
    for v in list(&j["cut"]) {
        for &i in ing(&v[0]).iter() {
            cut.entry(i).or_default().push(out(&v[1], &v[2]));
        }
    }
    let transmute = list(&j["transmute"]).iter().map(|v| (ing(&v[0]), ing(&v[1]), must(&v[2]))).collect();
    let mut bake = HashMap::new();
    for way in BAKES {
        for v in list(&j[way]) {
            bake.extend(ing(&v[0]).iter().map(|&i| ((way, i), (out(&v[1], &v[2]), num(&v[3])))));
        }
    }
    let slice = list(&j["slice"]).iter().flat_map(|v| ing(&v[0]).iter().map(|&i| (i, out(&v[1], &v[2]))).collect::<Vec<_>>()).collect();
    let combine = list(&j["combine"]).iter().map(|v| (list(&v[0]).iter().map(ing).collect(), out(&v[1], &v[2]))).collect();
    let workbench =
        list(&j["workbench"]).iter().map(|v| Bench { need: list(&v[0]).iter().map(|m| (ing(&m[0]), num(&m[1]) as u8)).collect(), out: out(&v[1], &v[2]) }).collect();
    let remain = map(&j["remain"]).iter().filter_map(|(k, v)| Some((r.item(k)?, id(v)?))).collect();
    let axe = map(&j["axe"]).into_iter().map(|(k, v)| (k, (v[0].as_str().unwrap().into(), v[1].as_str().unwrap().into()))).collect();
    let (smelt, campfire) = (cook(&j["smelt"]), cook(&j["campfire"]));
    let mut fuel: HashMap<BlockId, u16> = map(&j["fuel"]).iter().filter_map(|(k, v)| Some((r.item(k)?, num(v)))).collect();
    // 模组物品自己带的燃烧刻数（ItemProps::cooking_fuel，mod-item-actions design.md D6）
    fuel.extend(r.items.iter().filter(|i| i.fuel > 0).map(|i| (i.id, i.fuel)));
    let compost = map(&j["compost"]).iter().filter_map(|(k, v)| Some((r.item(k)?, num(v) as u8))).collect();
    let loot = match j["loot"].take() {
        Value::Object(m) => m.into_iter().collect(),
        _ => unreachable!("rules.json 没有掉落表"),
    };
    Rules { book, shaped, loose, transmute, smelt, campfire, cut, fuel, compost, remain, tags, loot, bake, slice, combine, workbench, axe, jar_cook: HashMap::new(), custom: Default::default(), jar_loot: Default::default() }
}

/// 掉落表里要看的东西。
pub struct Loot<'a> {
    pub block: BlockId,
    /// 手里的工具。
    pub tool: Slot,
    /// 上 / 下几格的方块（高草要看另一半）。
    pub above: &'a dyn Fn(i32) -> BlockId,
    /// 0..1 的随机数。
    pub random: &'a mut dyn FnMut() -> f64,
}

impl Loot<'_> {
    fn state(&self, id: BlockId, v: &Value) -> bool {
        let r = reg();
        let n = r.block(id).name;
        let name_ok = match &v["block"] {
            Value::Array(l) => l.iter().any(|x| x == n),
            x => x == n,
        };
        name_ok && v["state"].as_object().is_none_or(|m| m.iter().all(|(k, x)| x.as_str().is_none_or(|x| r.is(id, k, x))))
    }

    fn cond(&mut self, v: &Value) -> bool {
        match v {
            Value::Null | Value::Bool(true) => true,
            Value::Bool(false) => false,
            Value::String(s) => self.tool.is_some_and(|t| t.name() == s || s == "pickaxe" && t.name().ends_with("_pickaxe")),
            v => {
                if let Some(l) = v["all"].as_array() {
                    l.iter().all(|x| self.cond(x))
                } else if let Some(l) = v["any"].as_array() {
                    l.iter().any(|x| self.cond(x))
                } else if let Some(x) = v.get("not") {
                    !self.cond(x)
                } else if let Some(c) = v["chance"].as_f64() {
                    (self.random)() < c
                } else if let Some(d) = v["dy"].as_i64() {
                    self.state((self.above)(d as i32), v)
                } else {
                    self.state(self.block, v)
                }
            }
        }
    }

    fn num(&mut self, v: &Value) -> i64 {
        match v {
            Value::Array(a) if a[0] == "u" => {
                let (lo, hi) = (a[1].as_f64().unwrap_or(1.0), a[2].as_f64().unwrap_or(1.0));
                lo as i64 + ((self.random)() * (hi - lo + 1.0)) as i64
            }
            Value::Array(a) => (0..a[1].as_i64().unwrap_or(0)).filter(|_| (self.random)() < a[2].as_f64().unwrap_or(0.0)).count() as i64,
            v => v.as_i64().unwrap_or(1),
        }
    }

    /// 一条；返回有没有命中（alternatives 命中第一条就停）。
    fn entry(&mut self, v: &Value, out: &mut Vec<Stack>) -> bool {
        if !self.cond(&v["if"]) {
            return false;
        }
        if let Some(l) = v["alt"].as_array() {
            return l.iter().any(|x| self.entry(x, out));
        }
        let Some(id) = v["item"].as_str().and_then(|n| reg().item(n)) else { return true };
        let mut n = 1;
        for m in v["mod"].as_array().into_iter().flatten() {
            if self.cond(&m[2]) {
                let k = self.num(&m[1]);
                n = match m[0].as_str() {
                    Some("set") => k,
                    Some("add") => n + k,
                    _ => n.min(k),
                };
            }
        }
        if n > 0 {
            out.push(Stack::new(id, n.min(64) as u8));
        }
        true
    }
}

/// 用这个工具挖这个方块的速度。
pub fn mine_speed(tool: Slot, id: BlockId) -> f32 {
    let Some(n) = tool.map(|t| t.name()) else { return 1.0 };
    let r = reg();
    let b = r.block(id);
    if n == "shears" {
        return if b.name == "cobweb" || b.is("LeavesBlock") {
            15.0
        } else if r.tag(id, "wool") {
            5.0
        } else if b.name == "vine" || b.name == "glow_lichen" {
            2.0
        } else {
            1.0
        };
    }
    let Some((m, kind)) = n.split_once('_') else { return 1.0 };
    let speed = match m {
        "flint" => 4.0,
        "wooden" => 2.0,
        "stone" => 4.0,
        "copper" => 5.0,
        "iron" => 6.0,
        "diamond" => 8.0,
        "golden" => 12.0,
        _ => return 1.0,
    };
    match kind {
        "sword" if b.name == "cobweb" => 15.0,
        "sword" if r.tag(id, "sword_instantly_mines") => 1e9,
        "sword" if r.tag(id, "sword_efficient") => 1.5,
        "pickaxe" | "axe" | "shovel" | "hoe" if r.tag(id, &format!("mineable/{kind}")) => speed,
        // 农夫乐事的刀（KnifeItem：minesAndDrops farmersdelight:mineable/knife）
        "knife" if crate::food::btag(id, "farmersdelight:mineable/knife") => speed,
        _ => 1.0,
    }
}

/// 用这个工具挖下来掉不掉东西（hasCorrectToolForDrops）。
pub fn can_harvest(tool: Slot, id: BlockId) -> bool {
    let r = reg();
    let b = r.block(id);
    if !b.needs_tool {
        return true;
    }
    let Some(n) = tool.map(|t| t.name()) else { return false };
    if b.name == "cobweb" {
        return n == "shears" || n.ends_with("_sword");
    }
    let Some((m, kind)) = n.split_once('_') else { return false };
    if kind == "knife" {
        if !crate::food::btag(id, "farmersdelight:mineable/knife") {
            return false;
        }
    }
    let wrong = match m {
        "flint" => "incorrect_for_stone_tool",
        "wooden" => "incorrect_for_wooden_tool",
        "golden" => "incorrect_for_gold_tool",
        "stone" => "incorrect_for_stone_tool",
        "copper" => "incorrect_for_copper_tool",
        "iron" => "incorrect_for_iron_tool",
        "diamond" => "incorrect_for_diamond_tool",
        _ => return false,
    };
    !r.tag(id, wrong) && (kind == "knife" || r.tag(id, &format!("mineable/{kind}")))
}

/// 无序配方逐个配对；原料最多 9 个，简单回溯就够。
/// 和 fit 一样，记下第 k 样原料配的是第几件。
fn fit_assign(need: &[Ids], used: &mut [bool], items: &[Stack], pick: &mut [usize], k: usize) -> bool {
    let Some(want) = need.get(k) else { return true };
    for i in 0..items.len() {
        if !used[i] && want.contains(&items[i].id) {
            used[i] = true;
            pick[k] = i;
            if fit_assign(need, used, items, pick, k + 1) {
                return true;
            }
            used[i] = false;
        }
    }
    false
}

fn fit(need: &[Ids], used: &mut [bool], items: &[Stack]) -> bool {
    let Some((k, rest)) = need.split_first() else { return true };
    for i in 0..items.len() {
        if !used[i] && k.contains(&items[i].id) {
            used[i] = true;
            if fit(rest, used, items) {
                return true;
            }
            used[i] = false;
        }
    }
    false
}

/// 已填地图的编号带上这一位：放大一级，拿到手以后才真的建新地图（Level::settle_map）。
pub const ZOOM: u32 = 1 << 31;

/// 结果跟着原料变的：烟花、烟火之星、复制地图、放大地图。
/// 荧石、火焰弹、头颅这些没搬：闪烁用荧光墨囊，大球用木炭，星形用金粒，喷发用羽毛，拖尾还是钻石。
/// SkewerRecipeCraftingRecipe.matches：正好两样，一张空白菜谱 + 一串能记的串。
fn skewer_book(items: &[Stack]) -> Option<Stack> {
    let [a, b] = items else { return None };
    let (paper, s) = if a.name() == "recipe_item" { (a, b) } else { (b, a) };
    let ok = crate::food::kg::is_raw(s.id) || s.name() == "ordinary_skewer" || s.name() == "secret_skewer" && s.tag != 0;
    (paper.name() == "recipe_item" && paper.tag == 0 && ok).then_some(*s)
}

fn special(grid: &[Slot], w: usize, items: &[Stack]) -> Slot {
    if items.iter().any(|s| crate::backpack::is_backpack(s.id)) {
        return crate::backpack::dye(grid, w);
    }
    // 沉浸工程 RGBColourationRecipe（curtain_colour）：条帘 + 染料
    if w >= 2 && items.iter().any(|s| s.name() == "strip_curtain") {
        return crate::tech::curtain::craft(items);
    }
    // 森罗烧烤 SkewerRecipeCraftingRecipe：空白菜谱 + 一串生串（诅咒串、秘制串）= 记着它的串谱（串留在格子里）
    if let Some(s) = skewer_book(items) {
        return Stack::named("skewer_recipe_book", 1).map(|b| Stack { tag: crate::food::kg::book_tag(&s), ..b });
    }
    // 森罗烧烤 ClearSeasoningCraftingRecipe：单放一瓶调料（待摇匀、特制、加过料的空瓶）倒干净，得一个空瓶
    if let [b] = items
        && (matches!(b.name(), "pending_seasoning" | "special_seasoning") || b.name() == "empty_seasoning_bottle" && b.tag != 0)
    {
        return Stack::named("empty_seasoning_bottle", 1);
    }
    use crate::item::{Burst, Firework, firework, firework_dye, firework_id};
    let count = |n: &str| items.iter().filter(|s| s.name() == n).count();
    let (maps, stars, powder) = (count("filled_map"), count("firework_star"), count("gunpowder"));
    if maps == 1 {
        let m = items.iter().find(|s| s.name() == "filled_map")?;
        if m.tag == 0 || m.tag & ZOOM != 0 {
            return None;
        }
        let blank = count("map");
        if blank > 0 && blank + 1 == items.len() {
            return Some(Stack { count: blank as u8 + 1, ..*m });
        }
        let ring = w == 3 && items.len() == 9 && count("paper") == 8 && grid[4].is_some_and(|s| s.name() == "filled_map");
        return ring.then_some(Stack { count: 1, tag: m.tag | ZOOM, ..*m });
    }
    if let [a, b] = items
        && a.name() == "door_mat"
        && b.name() == "door_mat"
        && (a.tag == 0) != (b.tag == 0)
    {
        // 照着画过的门垫再画一张
        return Some(Stack { count: 2, ..if a.tag != 0 { *a } else { *b } });
    }
    let dyes: Vec<u32> = items.iter().filter_map(|s| firework_dye(s.name())).collect();
    if stars == 1 && !dyes.is_empty() && dyes.len() + 1 == items.len() {
        let s = items.iter().find(|s| s.name() == "firework_star")?;
        let mut f = firework(s.tag).clone();
        f.bursts.first_mut()?.fade = dyes;
        return Some(Stack { count: 1, tag: firework_id(&f), ..*s });
    }
    if powder == 1 && stars == 0 && !dyes.is_empty() {
        // data/minecraft/recipe/firework_star.json；火焰弹、荧石粉现在游戏里没有
        let shapes: Vec<u8> = items.iter().filter_map(|s| match s.name() {
            "fire_charge" => Some(1),
            "gold_nugget" => Some(2),
            "player_head" | "creeper_head" | "zombie_head" | "skeleton_skull" | "wither_skeleton_skull" | "dragon_head" | "piglin_head" => Some(3),
            "feather" => Some(4),
            _ => None,
        }).collect();
        let (trail, twinkle) = (count("diamond"), count("glowstone_dust"));
        if shapes.len() > 1 || trail > 1 || twinkle > 1 || 1 + dyes.len() + shapes.len() + trail + twinkle != items.len() {
            return None;
        }
        let b = Burst { shape: shapes.first().copied().unwrap_or(0), colors: dyes, fade: Vec::new(), trail: trail > 0, twinkle: twinkle > 0 };
        return Some(Stack { tag: firework_id(&Firework { flight: 1, bursts: vec![b] }), ..Stack::named("firework_star", 1)? });
    }
    if (1..=3).contains(&powder) && count("paper") == 1 && powder + 1 + stars == items.len() {
        let bursts = items.iter().filter(|s| s.name() == "firework_star").filter_map(|s| firework(s.tag).bursts.first().cloned()).collect();
        return Some(Stack { tag: firework_id(&Firework { flight: powder as u8, bursts }), ..Stack::named("firework_rocket", 3)? });
    }
    None
}

impl Rules {
    pub fn tag(&self, t: &str) -> &[BlockId] {
        self.tags.get(t).map_or(&[], |v| v)
    }

    pub fn tags(&self) -> impl Iterator<Item = (&str, &[BlockId])> {
        self.tags.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }

    pub fn fuel(&self, id: BlockId) -> u16 {
        self.fuel.get(&id).copied().unwrap_or(0)
    }

    /// 堆肥成功的百分比。
    pub fn compost(&self, id: BlockId) -> Option<u8> {
        self.compost.get(&id).copied()
    }

    pub fn remainder(&self, id: BlockId) -> Slot {
        self.remain.get(&id).map(|&i| Stack::new(i, 1))
    }

    pub fn smelt(&self, id: BlockId) -> Option<(BlockId, u16)> {
        self.smelt.get(&id).copied()
    }

    /// 这种炉子能不能烧它：高炉只烧矿和金属工具，烟熏炉只烧食物，都快一倍。
    pub fn smelt_in(&self, furnace: &str, id: BlockId) -> Option<(BlockId, u16)> {
        let (out, time) = self.smelt(id)?;
        let n = crate::item::name(id);
        let ok = match furnace {
            "blast_furnace" => {
                let metal = ["iron_", "golden_", "copper_", "chainmail_"].iter().any(|m| n.starts_with(m)) && Stack::new(id, 1).durability() > 0;
                n.starts_with("raw_") || n.ends_with("_ore") || n == "ancient_debris" || metal
            }
            "smoker" => self.campfire(id).is_some(),
            _ => return Some((out, time)),
        };
        ok.then_some((out, time / 2))
    }

    /// 这种炉子（方块短名）烧它出什么、烧多少刻：先看 [`Self::smelt_in`]，再看模组 jar 里这种炉子的配方，后者一次可以出
    /// 几个（mod-recipes-loot design.md D2）。
    pub fn cook_in(&self, furnace: &str, id: BlockId) -> Option<(Stack, u16)> {
        self.smelt_in(furnace, id).map(|(o, t)| (Stack::new(o, 1), t)).or_else(|| self.jar_cooked(furnace, id))
    }

    fn jar_cooked(&self, station: &str, id: BlockId) -> Option<(Stack, u16)> {
        if self.jar_cook.is_empty() {
            return None;
        }
        let station = ["furnace", "blast_furnace", "smoker", "campfire"].into_iter().find(|s| *s == station)?;
        self.jar_cook.get(&(station, id)).copied()
    }

    /// 营火上烤它出什么、烤多少刻：先看 [`Self::campfire`]，再看模组 jar 的（mod-recipes-loot design.md D2）。
    pub fn campfire_cook(&self, id: BlockId) -> Option<(Stack, u16)> {
        self.campfire(id).map(|(o, t)| (Stack::new(o, 1), t)).or_else(|| self.jar_cooked("campfire", id))
    }

    /// 能当燃料的东西。
    pub fn fuels(&self) -> Vec<BlockId> {
        let mut v: Vec<BlockId> = self.fuel.keys().copied().collect();
        v.sort_by_key(|&i| crate::item::name(i));
        v
    }

    pub fn campfire(&self, id: BlockId) -> Option<(BlockId, u16)> {
        self.campfire.get(&id).copied()
    }

    /// 放进这种机器（BAKES）里变成什么、要多久。
    pub fn bake(&self, way: &'static str, id: BlockId) -> Option<(Stack, u16)> {
        self.bake.get(&(way, id)).copied()
    }

    /// 这种机器的全部配方。
    pub fn bakes(&self, way: &'static str) -> Vec<(BlockId, Stack, u16)> {
        let mut v: Vec<_> = self.bake.iter().filter(|(k, _)| k.0 == way).map(|(k, v)| (k.1, v.0, v.1)).collect();
        v.sort_by_key(|r| r.0);
        v
    }

    /// 砧板上拿刀切出什么。
    pub fn slice(&self, id: BlockId) -> Option<Stack> {
        self.slice.get(&id).copied()
    }

    pub fn slices(&self) -> Vec<(BlockId, Stack)> {
        let mut v: Vec<_> = self.slice.iter().map(|(a, b)| (*a, *b)).collect();
        v.sort_by_key(|r| r.0);
        v
    }

    pub fn cut(&self, id: BlockId) -> &[Stack] {
        self.cut.get(&id).map_or(&[], |v| v)
    }

    pub fn axe(&self, name: &str) -> Option<(&str, &str)> {
        self.axe.get(name).map(|(a, b)| (a.as_str(), b.as_str()))
    }

    /// 蜂蜡涂上去变成哪个方块（斧头刮蜡反过来）。
    pub fn wax(&self, name: &str) -> Option<&str> {
        self.axe.iter().find(|(k, v)| k.starts_with("waxed_") && v.0 == name).map(|(k, _)| k.as_str())
    }

    /// 铜的下一级锈（斧头刮锈反过来）。
    pub fn rust(&self, name: &str) -> Option<&str> {
        self.axe.iter().find(|(k, v)| !k.starts_with("waxed_") && v.1 == "item.axe.scrape" && v.0 == name).map(|(k, _)| k.as_str())
    }

    /// w 列的合成格里摆着这些，能合成什么。
    pub fn craft(&self, grid: &[Slot], w: usize) -> Slot {
        let mut out = None;
        self.crafts(grid, w, &mut |s| {
            out = Some(s);
            false
        });
        out
    }

    /// 同一摆法能合出来的所有东西（不重样）。平时只有一种；多了就让人挑（Polymorph）。
    pub fn craft_all(&self, grid: &[Slot], w: usize) -> Vec<Stack> {
        let mut out: Vec<Stack> = Vec::new();
        self.crafts(grid, w, &mut |s| {
            if !out.iter().any(|o| o.same(&s) && o.count == s.count) {
                out.push(s);
            }
            true
        });
        out
    }

    /// 挨个把能合出来的交给 f，它说 false 就停。
    fn crafts(&self, grid: &[Slot], w: usize, f: &mut dyn FnMut(Stack) -> bool) {
        let full: Vec<(usize, usize)> = (0..grid.len()).filter(|&i| grid[i].is_some()).map(|i| (i % w, i / w)).collect();
        let Some(x0) = full.iter().map(|p| p.0).min() else { return };
        let (x1, y0, y1) = full.iter().fold((0, usize::MAX, 0), |a, p| (a.0.max(p.0), a.1.min(p.1), a.2.max(p.1)));
        let (rw, rh) = (x1 - x0 + 1, y1 - y0 + 1);
        for s in self.shaped.iter().filter(|s| s.w == rw && s.h == rh) {
            let matches = |flip: bool| {
                (0..rh * rw).all(|i| {
                    let (x, y) = (i % rw, i / rw);
                    let k = &s.key[y * rw + if flip { rw - 1 - x } else { x }];
                    match grid[(y0 + y) * w + x0 + x] {
                        None => k.is_empty(),
                        Some(g) => k.contains(&g.id),
                    }
                })
            };
            if matches(false) || matches(true) {
                let mut out = s.out;
                if s.keep
                    && let Some(g) = grid.iter().flatten().find(|g| crate::backpack::is_backpack(g.id) || crate::backpack::upgrade_info(g.id).is_some())
                {
                    (out.tag, out.title) = (g.tag, g.title);
                }
                if !f(out) {
                    return;
                }
            }
        }
        let items: Vec<Stack> = grid.iter().flatten().copied().collect();
        if let Some(s) = special(grid, w, &items)
            && !f(s)
        {
            return;
        }
        for l in self.loose.iter().filter(|l| l.items.len() == items.len() && fit(&l.items, &mut vec![false; items.len()], &items)) {
            if !f(l.out) {
                return;
            }
        }
        if let [a, b] = items[..] {
            for (from, with, out) in &self.transmute {
                for (a, b) in [(a, b), (b, a)] {
                    if from.contains(&a.id) && with.contains(&b.id) && a.id != *out && !f(Stack { id: *out, count: 1, ..a }) {
                        return;
                    }
                }
            }
            // 两把同样的工具合成一把：耐久相加再加 5%。
            let max = a.durability();
            if max > 0 && a.id == b.id && a.count == 1 && b.count == 1 {
                let left = (max - a.damage) + (max - b.damage) + max / 20;
                f(Stack { damage: max.saturating_sub(left), title: 0, ..a });
            }
        }
    }

    /// 合成出什么、每格对上的是哪样原料（装配机的 DefaultAssemblerAdapter.getQueriedInputs 用）。
    /// 有形状的按位置、没形状的按 RecipeMatcher 的配对；特殊配方、染色、修工具就按格子里的那件。
    pub fn craft_match(&self, grid: &[Slot], w: usize) -> Option<(Stack, Vec<Option<Ids>>)> {
        let full: Vec<(usize, usize)> = (0..grid.len()).filter(|&i| grid[i].is_some()).map(|i| (i % w, i / w)).collect();
        let x0 = full.iter().map(|p| p.0).min()?;
        let (x1, y0, y1) = full.iter().fold((0, usize::MAX, 0), |a, p| (a.0.max(p.0), a.1.min(p.1), a.2.max(p.1)));
        let (rw, rh) = (x1 - x0 + 1, y1 - y0 + 1);
        for s in self.shaped.iter().filter(|s| s.w == rw && s.h == rh) {
            for flip in [false, true] {
                let key = |x: usize, y: usize| &s.key[y * rw + if flip { rw - 1 - x } else { x }];
                let ok = (0..rh * rw).all(|i| {
                    let (x, y) = (i % rw, i / rw);
                    match grid[(y0 + y) * w + x0 + x] {
                        None => key(x, y).is_empty(),
                        Some(g) => key(x, y).contains(&g.id),
                    }
                });
                if ok {
                    let q = (0..grid.len()).map(|i| grid[i].map(|_| key(i % w - x0, i / w - y0).clone())).collect();
                    return Some((self.craft(grid, w)?, q));
                }
            }
        }
        let cells: Vec<usize> = (0..grid.len()).filter(|&i| grid[i].is_some()).collect();
        let items: Vec<Stack> = cells.iter().map(|&i| grid[i].unwrap()).collect();
        let out = self.craft(grid, w)?;
        for l in self.loose.iter().filter(|l| l.items.len() == items.len() && l.out.id == out.id) {
            let mut used = vec![false; items.len()];
            let mut pick = vec![usize::MAX; items.len()];
            if fit_assign(&l.items, &mut used, &items, &mut pick, 0) {
                let mut q = vec![None; grid.len()];
                for (k, &it) in pick.iter().enumerate() {
                    q[cells[it]] = Some(l.items[k].clone());
                }
                return Some((out, q));
            }
        }
        Some((out, grid.iter().map(|g| g.map(|g| Box::from([g.id]) as Ids)).collect()))
    }

    /// 合成一次：每格吃掉一个，桶之类的留下空桶。放不回格子的返回出来。
    pub fn consume(&self, grid: &mut [Slot]) -> Vec<Stack> {
        let mut spill = Vec::new();
        let items: Vec<Stack> = grid.iter().flatten().copied().collect();
        let keep = skewer_book(&items).map(|s| s.id);
        for s in grid.iter_mut() {
            let Some(g) = *s else { continue };
            // getRemainingItems：记进串谱的串原样留下
            if Some(g.id) == keep {
                continue;
            }
            *s = g.with(g.count - 1);
            if let Some(r) = self.remainder(g.id) {
                if s.is_none() { *s = Some(r) } else { spill.push(r) }
            }
        }
        spill
    }

    /// 挖掉这个方块掉什么。
    pub fn drops(&self, c: Loot) -> Vec<Stack> {
        self.block_loot(c, None)
    }

    /// 同 [`Self::drops`]，方块是被带衰减的爆炸炸掉的，`radius` 是爆炸的威力（26.3 `EXPLOSION_RADIUS`，
    /// mod-recipes-loot design.md D5）；`None` = 不是。
    pub fn drops_exploded(&self, c: Loot, radius: Option<f32>) -> Vec<Stack> {
        self.block_loot(c, radius)
    }

    /// 按名字掷一张掉落表（方块的是方块名；屠宰工艺的肉钩、屠宰台、屠宰刀是 butchercraft:meat_hook/skin_cow 这样）。
    pub fn table(&self, name: &str, mut c: Loot) -> Vec<Stack> {
        let r = reg();
        let mut out = Vec::new();
        match self.loot.get(name) {
            None => {}
            Some(Value::Number(_)) => out.extend(r.item_id(c.block).map(|i| Stack::new(i, 1))),
            Some(v) => {
                for p in v.as_array().into_iter().flatten() {
                    if !c.cond(&p["if"]) {
                        continue;
                    }
                    let n = if p["n"].is_null() { 1 } else { c.num(&p["n"]) };
                    for _ in 0..n {
                        for e in p["e"].as_array().into_iter().flatten() {
                            c.entry(e, &mut out);
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: usize, l: &[&str]) -> Vec<Slot> {
        let mut g: Vec<Slot> = l.iter().map(|n| if n.is_empty() { None } else { Some(Stack::named(n, 1).unwrap_or_else(|| panic!("{n}"))) }).collect();
        g.resize(w * w, None);
        g
    }

    fn id(n: &str) -> BlockId {
        reg().item(n).unwrap()
    }

    /// WarBorn 配方里的材料名都得是真有的东西（没有的会被悄悄丢掉）。
    #[test]
    fn warborn_ingredients() {
        let j: Value = serde_json::from_str(include_str!("../data/warborn_rules.json")).unwrap();
        let check = |v: &Value| {
            for n in v.as_str().unwrap().split('|').filter(|s| !s.is_empty() && !s.starts_with('#')) {
                assert!(Stack::named(n, 1).is_some(), "WarBorn 配方材料不存在：{n}");
            }
        };
        for r in j["shaped"].as_array().unwrap() {
            r[1].as_array().unwrap().iter().for_each(check);
        }
        for r in j["loose"].as_array().unwrap() {
            r[0].as_array().unwrap().iter().for_each(check);
        }
        for r in j["transmute"].as_array().unwrap() {
            check(&r[0]);
            check(&r[1]);
        }
        let r = rules();
        let out = |w, l: &[&str]| r.craft(&grid(w, l), w).map(|s| (s.name(), s.count));
        assert_eq!(out(3, &["paper", "paper", "paper", "", "string", ""]), Some(("arm_bandage", 1)));
    }

    /// 原料或产物不在游戏里的配方要去掉（old-mods-off design.md D2）：有形状的留着的话，缺的那格会变成空格。
    #[test]
    fn drops_recipes_with_missing_parts() {
        let mut j = serde_json::json!({
            "shaped": [[2, ["stick", "", "gone", "stick"], "ladder", 3], [1, ["stick", "stick"], "ladder", 3], [1, ["stick"], "gone", 1], [1, ["gone|stick"], "ladder", 1]],
            "loose": [[["stick", "gone"], "ladder", 1], [["stick"], "blueprint#x", 1]],
            "smelt": [["gone", "stick", 200], ["stick", "ladder", 200]],
            "workbench": [[[["gone", 2]], "ladder", 1], [[["stick", 2]], "ladder", 1]],
        });
        let any_of = |v: &Value| v.as_str().unwrap().split('|').any(|s| s != "gone");
        drop_missing(&mut j, &|n| n != "gone", &any_of);
        assert_eq!(j["shaped"], serde_json::json!([[1, ["stick", "stick"], "ladder", 3], [1, ["gone|stick"], "ladder", 1]]));
        assert_eq!(j["loose"], serde_json::json!([[["stick"], "blueprint#x", 1]]));
        assert_eq!(j["smelt"], serde_json::json!([["stick", "ladder", 200]]));
        assert_eq!(j["workbench"], serde_json::json!([[[["stick", 2]], "ladder", 1]]));
    }

    #[test]
    fn crafting() {
        let r = rules();
        let out = |w, l: &[&str]| r.craft(&grid(w, l), w).map(|s| (s.name(), s.count));
        assert_eq!(out(2, &["oak_log"]), Some(("oak_planks", 4)));
        assert_eq!(out(3, &["", "", "", "", "oak_planks", "", "", "birch_planks", ""]), Some(("stick", 4)));
        assert_eq!(out(3, &["iron_ingot", "iron_ingot", "iron_ingot", "", "stick", "", "", "stick", ""]), Some(("iron_pickaxe", 1)));
        assert_eq!(out(3, &["cobblestone", "cobblestone", "", "cobblestone", "stick", "", "", "stick", ""]), Some(("stone_axe", 1)));
        // 镜像摆也行
        assert_eq!(out(3, &["", "cobblestone", "cobblestone", "", "stick", "cobblestone", "", "stick", ""]), Some(("stone_axe", 1)));
        assert_eq!(out(3, &["gunpowder", "sand", "gunpowder", "sand", "gunpowder", "sand", "gunpowder", "sand", "gunpowder"]), Some(("tnt", 1)));
        assert_eq!(out(2, &["dirt", "stone"]), None);
        assert_eq!(out(3, &["pale_oak_log", "", "", "resin_block", "", "", "pale_oak_log"]), Some(("creaking_heart", 1)));
        // 原版没有鞘翅、火药、羊毛拆线的配方；缺石英、荧石、弓这些料的配方就做不了，不拿别的顶替
        assert_eq!(out(3, &["feather", "string", "feather", "feather", "leather", "feather", "feather", "", "feather"]), None);
        assert_eq!(out(2, &["coal", "bone_meal", "clay_ball"]), None);
        assert_eq!(out(2, &["white_wool"]), None);
        assert_eq!(out(3, &["cobblestone", "cobblestone", "cobblestone", "redstone", "redstone", "amethyst_shard", "cobblestone", "cobblestone", "cobblestone"]), None);
        assert_eq!(out(2, &["cobblestone", "amethyst_shard", "amethyst_shard", "cobblestone"]), None);
        assert_eq!(out(2, &["gunpowder", "paper"]), Some(("firework_rocket", 3)));
        assert_eq!(out(2, &["stick", "", "string", "carrot"]), Some(("carrot_on_a_stick", 1)));
        assert_eq!(out(3, &["gunpowder", "red_dye", "charcoal"]), None);
        assert_eq!(out(3, &["gunpowder", "red_dye", "glow_ink_sac"]), None);
        let star = r.craft(&grid(3, &["gunpowder", "red_dye", "diamond", "creeper_head"]), 3).unwrap();
        let b = &crate::item::firework(star.tag).bursts[0];
        assert!(star.name() == "firework_star" && b.shape == 3 && b.trail && !b.twinkle && b.colors == [0xB3312C]);
        let mut g = grid(3, &["gunpowder", "gunpowder", "paper"]);
        g[3] = Some(star);
        let rocket = r.craft(&g, 3).unwrap();
        let f = crate::item::firework(rocket.tag);
        assert!(rocket.count == 3 && f.flight == 2 && f.bursts.len() == 1);
        let map = Stack { tag: 5, ..Stack::named("filled_map", 1).unwrap() };
        let mut g = grid(3, &["paper"; 9]);
        g[4] = Some(map);
        assert_eq!(r.craft(&g, 3).unwrap().tag, 5 | ZOOM);
        let mut g = grid(2, &["map", "map"]);
        g[2] = Some(map);
        assert_eq!(r.craft(&g, 2).map(|s| (s.tag, s.count)), Some((5, 3)));
        assert_eq!(r.smelt(id("sand")).map(|x| crate::item::name(x.0)), Some("glass"));
        assert_eq!(r.fuel(id("coal")), 1600);
        assert!(r.cut(id("stone")).len() > 3);
        assert_eq!(r.rust("copper_block"), Some("exposed_copper"));
        assert_eq!(r.wax("copper_block"), Some("waxed_copper_block"));
        // 食物模组：农夫乐事的卷心菜箱、牛肉饼（熔炉）、熟饭的碗留下
        assert_eq!(out(3, &["cabbage"; 9]), Some(("cabbage_crate", 1)));
        assert_eq!(r.smelt(id("minced_beef")).map(|x| crate::item::name(x.0)), Some("beef_patty"));
        assert_eq!(r.fuel(id("oil")), 1600);
        let f = crate::vitals::food("hamburger").unwrap();
        assert!(f.nutrition == 11 && (f.modifier * 22.0 - 17.6).abs() < 0.01);
    }

    #[test]
    fn drops() {
        let drop = |b: &str, tool: &str| {
            let mut s = 0.3;
            let mut random = || {
                s = (s * 7.13 + 0.17) % 1.0;
                s
            };
            let d = rules().drops(Loot { block: reg().parse(b).unwrap(), tool: Stack::named(tool, 1), above: &|_| 0, random: &mut random });
            d.iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>()
        };
        assert_eq!(drop("stone", "wooden_pickaxe"), [("cobblestone", 1)]);
        assert_eq!(drop("grass_block", ""), [("dirt", 1)]);
        assert_eq!(drop("oak_leaves", "shears"), [("oak_leaves", 1)]);
        assert_eq!(drop("oak_slab[type=double]", ""), [("oak_slab", 2)]);
        assert_eq!(drop("glass", ""), []);
        assert_eq!(drop("wheat[age=7]", "")[0], ("wheat", 1));
        let b = |n: &str| reg().default_of(n).unwrap();
        assert!(can_harvest(Stack::named("iron_pickaxe", 1), b("diamond_ore")));
        assert!(!can_harvest(Stack::named("stone_pickaxe", 1), b("diamond_ore")));
        assert_eq!(mine_speed(Stack::named("diamond_shovel", 1), world::DIRT), 8.0);
    }
}
