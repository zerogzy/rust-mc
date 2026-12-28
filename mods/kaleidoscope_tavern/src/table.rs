//! 导出的表：方块（类、属性、每个状态的外形）、物品、配方、每种酒喝下去的效果。

use modapi::{BlockId, Effect, Stack, reg, rules};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

pub const NS: &str = "kaleidoscope_tavern:";

#[derive(Deserialize)]
pub struct Row {
    pub name: String,
    /// 自己的类。
    pub classes: Vec<String>,
    /// (属性, 值)，第一个值是默认的。
    pub props: Vec<(String, Vec<String>)>,
    /// 每个状态 [碰撞, 轮廓, 发光, 挡不挡]；全一样的只写一条。
    pub states: Vec<[u16; 4]>,
    pub hardness: f32,
    pub resistance: f32,
    pub sound: String,
    pub color: u8,
    pub tool: bool,
    pub lava: bool,
    pub instrument: String,
}

impl Row {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }
}

#[derive(Deserialize)]
pub struct Item {
    pub name: String,
    pub classes: Vec<String>,
    /// 在第几个创造栏。
    pub tab: Option<usize>,
    /// 放下来是哪个方块。
    pub block: Option<String>,
    pub stack: Option<u8>,
    /// 用完留下什么。
    pub left: Option<String>,
    /// 营养、饱和（不是系数）、随时能吃、吃几秒。
    pub food: Option<(i32, f32, bool, f32)>,
}

impl Item {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }
}

#[derive(Deserialize)]
pub struct Table {
    pub shapes: Vec<Vec<[f32; 6]>>,
    pub blocks: Vec<Row>,
    /// 按创造栏的次序。
    pub items: Vec<Item>,
    /// (名字, 图标)。
    pub tabs: Vec<(String, String)>,
}

pub static TABLE: LazyLock<Table> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/blocks.json")).expect("tables/blocks.json 是自己导出的"));

/// 引擎里原版的名字不带命名空间。
fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// 自己的物品名，去掉命名空间；别人的是 None。
pub fn own(s: &Stack) -> Option<&'static str> {
    s.name().strip_prefix(NS)
}

/// 自己的效果或者原版的。
pub fn effect(name: &str) -> Option<Effect> {
    Effect::parse(&format!("{NS}{name}")).or_else(|| Effect::parse(name))
}

/// 自己的物品，`n` 个。
pub fn st(name: &str, n: u8) -> Option<Stack> {
    Stack::named(&format!("{NS}{name}"), n)
}

/// 自己的方块的默认状态。
pub fn base(name: &str) -> BlockId {
    reg().default_of(&format!("{NS}{name}")).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 自己的方块名，去掉命名空间；别人的是 None。
pub fn block_name(id: BlockId) -> Option<&'static str> {
    reg().block(id).name.strip_prefix(NS)
}

// ---------------- 配方 ----------------

#[derive(Deserialize)]
#[serde(untagged)]
enum Ing {
    One(String),
    Any(Vec<Ing>),
}

impl Ing {
    fn ids(&self) -> Vec<BlockId> {
        match self {
            Ing::Any(l) => l.iter().flat_map(Ing::ids).collect(),
            Ing::One(s) => match s.strip_prefix('#') {
                Some(t) => rules().tag(short(t)).to_vec(),
                None => reg().item(short(s)).into_iter().collect(),
            },
        }
    }
}

#[derive(Deserialize)]
struct Raw {
    barrel: Vec<(Vec<Ing>, String, String, String, u8, i32)>,
    pressing_tub: Vec<(Ing, String, u16)>,
    shaker: Vec<(Vec<Ing>, String, u8)>,
    drinks: HashMap<String, Vec<Vec<Entry>>>,
}

static RAW: LazyLock<Raw> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/recipes.json")).expect("tables/recipes.json 是自己导出的"));

/// 酒桶的一条配方：料（各一格）、液体、容器、出什么、每级多少刻。
pub struct Brew {
    pub ins: Vec<Vec<BlockId>>,
    pub fluid: u16,
    pub carrier: BlockId,
    pub out: BlockId,
    pub time: i32,
}

/// 压榨桶的一条配方：料、液体、踩一下出多少。
pub struct Press {
    pub ins: Vec<BlockId>,
    pub fluid: u16,
    pub amount: u16,
}

/// 雪克杯的一条配方。
pub struct Shake {
    pub ins: Vec<Vec<BlockId>>,
    pub out: Stack,
}

pub struct Recipes {
    pub barrel: Vec<Brew>,
    pub tub: Vec<Press>,
    pub shaker: Vec<Shake>,
}

/// 要等注册表和标签都装好以后才用。
pub fn recipes() -> &'static Recipes {
    static ALL: LazyLock<Recipes> = LazyLock::new(|| {
        let item = |n: &str| reg().item(short(n)).unwrap_or_else(|| panic!("配方里的物品 {n} 没有"));
        let ins = |l: &Vec<Ing>| l.iter().map(Ing::ids).collect::<Vec<_>>();
        Recipes {
            barrel: RAW.barrel.iter().map(|(i, f, c, o, _, t)| Brew { ins: ins(i), fluid: fluid_of(f), carrier: item(c), out: item(o), time: *t }).collect(),
            tub: RAW.pressing_tub.iter().map(|(i, f, n)| Press { ins: i.ids(), fluid: fluid_of(f), amount: *n }).collect(),
            shaker: RAW.shaker.iter().map(|(i, o, n)| Shake { ins: ins(i), out: Stack::new(item(o), *n) }).collect(),
        }
    });
    &ALL
}

/// 手上的几样正好一样对一样（次序不管）。
pub fn matches(ins: &[Vec<BlockId>], have: &[BlockId]) -> bool {
    let Some((first, rest)) = have.split_first() else { return ins.is_empty() };
    ins.len() == have.len()
        && (0..ins.len()).any(|i| {
            ins[i].contains(first) && {
                let mut left = ins.to_vec();
                left.remove(i);
                matches(&left, rest)
            }
        })
}

// ---------------- 液体 ----------------

/// 酒桶、压榨桶能装的液体（种类 = 序号 + 1，0 = 没有）。
pub const FLUIDS: [&str; 8] = ["water", "lava", "grape_juice", "ice_grape_juice", "gold_grape_juice", "green_grape_juice", "sweet_berries_juice", "glow_berries_juice"];
/// 对应的桶。
pub const BUCKETS: [&str; 8] = [
    "water_bucket",
    "lava_bucket",
    "kaleidoscope_tavern:grape_bucket",
    "kaleidoscope_tavern:ice_grape_bucket",
    "kaleidoscope_tavern:gold_grape_bucket",
    "kaleidoscope_tavern:green_grape_bucket",
    "kaleidoscope_tavern:sweet_berries_bucket",
    "kaleidoscope_tavern:glow_berries_bucket",
];

/// 配方里的液体名 → 种类。
fn fluid_of(id: &str) -> u16 {
    let n = id.rsplit(':').next().unwrap_or(id);
    FLUIDS.iter().position(|f| *f == n).map_or(0, |i| i as u16 + 1)
}

/// 装满的桶 → 种类。
pub fn bucket_fluid(item: &str) -> u16 {
    BUCKETS.iter().position(|b| *b == item).map_or(0, |i| i as u16 + 1)
}

/// 倒出、装进的声音（果汁是普通桶声）。
pub fn bucket_sound(t: u16, fill: bool) -> &'static str {
    match (t, fill) {
        (2, false) => "item.bucket.empty_lava",
        (2, true) => "item.bucket.fill_lava",
        (_, false) => "item.bucket.empty",
        (_, true) => "item.bucket.fill",
    }
}

// ---------------- 喝下去的效果 ----------------

/// 一条喝下去的效果（DrinkEffectData.Entry）：效果名、秒、等级、概率。
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Entry(pub String, pub i32, pub u8, pub f32);

/// 每个酿造等级一组；不是喝的是空的。
pub fn drink_levels(name: &str) -> &'static [Vec<Entry>] {
    RAW.drinks.get(name).map_or(&[], |v| v)
}
