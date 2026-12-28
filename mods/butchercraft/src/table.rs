//! 导出的表：方块（类、属性、每个状态的外形）、物品、三种工作方块的配方。

use modapi::{BlockId, Effect, Slot, Stack, reg, rules};
use serde::Deserialize;
use std::sync::LazyLock;

pub const NS: &str = "butchercraft:";

#[derive(Deserialize)]
pub struct Row {
    pub name: String,
    /// 自己的类。
    pub classes: Vec<String>,
    /// 往上的原版类链。
    pub vanilla: Vec<String>,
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
    pub fire: bool,
}

impl Row {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }
}

/// 吃了上的效果：(效果, 刻, 等级, 概率)。
pub type Dose = (String, i32, u8, f32);

#[derive(Deserialize)]
pub struct Item {
    pub name: String,
    /// 放下来是哪个方块。
    pub block: Option<String>,
    pub stack: Option<u8>,
    /// 耐久。
    pub wear: Option<u16>,
    /// 合成时留下什么。
    pub left: Option<String>,
    /// 营养、饱和（不是系数）、随时能吃、吃几秒。
    pub food: Option<(i32, f32, bool, f32)>,
    #[serde(default)]
    pub effects: Vec<Dose>,
}

#[derive(Deserialize)]
pub struct Table {
    pub shapes: Vec<Vec<[f32; 6]>>,
    pub blocks: Vec<Row>,
    /// 按创造栏的次序。
    pub items: Vec<Item>,
    pub icon: String,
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

pub fn is_own(s: Slot, name: &str) -> bool {
    s.is_some_and(|s| own(&s) == Some(name))
}

/// 自己的效果或者原版的。
pub fn effect(name: &str) -> Option<Effect> {
    Effect::parse(&format!("{NS}{name}")).or_else(|| Effect::parse(name))
}

/// 掷一张掉落表，`table` 是全名。
pub fn roll(table: &str, tool: Slot, random: &mut dyn FnMut() -> f64) -> Vec<Stack> {
    rules().roll_table(table, tool, random)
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

/// AnimatedFloat：画面里一个会动的数，[最小, 最大, 偏移, 速度, 循环, 来回]。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Anim(pub f32, pub f32, pub f32, pub f32, pub bool, pub bool);

impl Anim {
    /// AnimatedFloat.animate(time)。不循环的：speed 第一次让 t + speed ≥ max 就被清成 0，以后一直是 max（渲染器的 timer 全局共用，
    /// 进游戏几帧就到了），这里直接取 max。
    pub fn at(&self, time: f32) -> f32 {
        let Anim(min, max, _, speed, looping, pingpong) = *self;
        let m = max - min;
        if m == 0.0 {
            return 0.0;
        }
        if !looping || speed == 0.0 {
            return max;
        }
        let t = time * speed % m;
        if pingpong && time * speed % (m * 2.0) >= m { m - t + min } else { t + min }
    }
}

/// 一步里画的东西（BlacklistedModel）：是不是单独的方块模型、模型或者物品的名字、位置旋转缩放各 xyz。
#[derive(Deserialize)]
pub struct Shown(pub bool, pub String, pub [[Anim; 3]; 3]);

impl Shown {
    pub fn item(&self) -> Slot {
        Stack::named(short(&self.1), 1)
    }
}

#[derive(Deserialize)]
struct RawStep {
    tool: Ing,
    count: u8,
    uses: u16,
    loot: String,
    effects: Vec<Dose>,
    models: Vec<Shown>,
}

#[derive(Deserialize)]
struct RawCut {
    carcass: Ing,
    steps: Vec<RawStep>,
}

#[derive(Deserialize)]
struct Raw {
    meat_hook: Vec<RawCut>,
    butcher_block: Vec<RawCut>,
    grinder: Vec<(Ing, Ing, u8, u16, String, u8)>,
}

/// 一步（AnimatedRecipeItemUse）。
pub struct Step {
    pub tool: Vec<BlockId>,
    pub count: u8,
    pub uses: u16,
    /// 掉落表的全名。
    pub loot: String,
    /// (效果, 刻, 等级, 概率)：掷出来的数不小于概率才上。
    pub effects: Vec<(Effect, i32, u8, f32)>,
    pub shown: Vec<Shown>,
}

/// 肉钩、屠宰台的一条配方。
pub struct Cut {
    pub carcass: Vec<BlockId>,
    pub steps: Vec<Step>,
}

/// 绞肉机的一条配方：料、刀头、一次几个料、摇几下、出什么。
pub struct Grind {
    pub input: Vec<BlockId>,
    pub tip: Vec<BlockId>,
    pub count: u8,
    pub grinds: u16,
    pub out: Stack,
}

pub struct Recipes {
    pub hook: Vec<Cut>,
    pub block: Vec<Cut>,
    pub grinder: Vec<Grind>,
}

/// 要等注册表和标签都装好以后才用。
pub fn recipes() -> &'static Recipes {
    static ALL: LazyLock<Recipes> = LazyLock::new(|| {
        let raw: Raw = serde_json::from_slice(include_bytes!("../tables/recipes.json")).expect("tables/recipes.json 是自己导出的");
        let step = |s: RawStep| Step {
            tool: s.tool.ids(),
            count: s.count,
            uses: s.uses,
            loot: s.loot,
            effects: s.effects.iter().filter_map(|(e, t, a, k)| Some((effect(e)?, *t, *a, *k))).collect(),
            shown: s.models,
        };
        let cuts = |l: Vec<RawCut>| l.into_iter().map(|c| Cut { carcass: c.carcass.ids(), steps: c.steps.into_iter().map(step).collect() }).collect();
        Recipes {
            hook: cuts(raw.meat_hook),
            block: cuts(raw.butcher_block),
            grinder: raw
                .grinder
                .iter()
                .filter_map(|(i, t, count, grinds, out, n)| Some(Grind { input: i.ids(), tip: t.ids(), count: *count, grinds: *grinds, out: Stack::named(short(out), *n)? }))
                .collect(),
        }
    });
    &ALL
}

/// 挂着、摆着的东西对得上的第一条。
pub fn cut(hook: bool, item: BlockId) -> Option<&'static Cut> {
    let r = recipes();
    if hook { &r.hook } else { &r.block }.iter().find(|r| r.carcass.contains(&item))
}

/// 料和刀头对得上的第一条是第几条。
pub fn grind(input: Slot, tip: Slot) -> Option<usize> {
    let (i, t) = (input?, tip?);
    recipes().grinder.iter().position(|g| g.input.contains(&i.id) && g.tip.contains(&t.id))
}
