//! 导出的表：方块（类、属性、每个状态的外形和光照）、工作站和各种炉子的配方、门垫的预设图。

use modapi::{BlockId, Stack, reg, rules};
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
pub struct Row {
    pub name: String,
    /// 自己的类链，从最细的开始。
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
    pub entity: bool,
    pub lava: bool,
    pub instrument: String,
}

impl Row {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }
}

#[derive(Deserialize)]
pub struct Table {
    pub shapes: Vec<Vec<[f32; 6]>>,
    pub blocks: Vec<Row>,
    /// 物品，按创造栏的次序。
    pub items: Vec<String>,
}

pub static TABLE: LazyLock<Table> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/blocks.json")).expect("tables/blocks.json 是自己导出的"));

/// 门垫的预设图：14 × 10，每格一个颜色编号。
pub static MATS: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| serde_json::from_slice(include_bytes!("../tables/mats.json")).expect("tables/mats.json 是自己导出的"));

/// 一格原料认哪些东西。
pub type Ids = Vec<BlockId>;

pub struct Bench {
    pub need: Vec<(Ids, u32)>,
    pub out: Stack,
}

/// 放进去、过一会儿变样的：(原料, 成品, 刻)。
type Bake = (Ids, Stack, u16);

pub struct Recipes {
    pub bench: Vec<Bench>,
    pub oven: Vec<Bake>,
    pub freeze: Vec<Bake>,
    pub fry: Vec<Bake>,
    pub microwave: Vec<Bake>,
    pub toast: Vec<Bake>,
    pub slice: Vec<(Ids, Stack)>,
    pub combine: Vec<(Vec<Ids>, Stack)>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Ing {
    One(String),
    Any(Vec<Ing>),
}

impl Ing {
    fn ids(&self) -> Ids {
        match self {
            Ing::Any(l) => l.iter().flat_map(Ing::ids).collect(),
            Ing::One(s) => match s.strip_prefix('#') {
                Some(t) => rules().tag(short(t)).to_vec(),
                None => item(s).into_iter().collect(),
            },
        }
    }
}

#[derive(Deserialize)]
struct Raw {
    workbench: Vec<(Vec<(Ing, u32)>, String, u8)>,
    oven: Vec<(Ing, String, u8, u16)>,
    freeze: Vec<(Ing, String, u8, u16)>,
    fry: Vec<(Ing, String, u8, u16)>,
    microwave: Vec<(Ing, String, u8, u16)>,
    toast: Vec<(Ing, String, u8, u16)>,
    slice: Vec<(Ing, String, u8)>,
    combine: Vec<(Vec<Ing>, String, u8)>,
}

/// 引擎里原版的名字不带命名空间。
fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

fn item(s: &str) -> Option<BlockId> {
    reg().item(short(s))
}

/// 要等注册表和标签都装好以后才用。
pub fn recipes() -> &'static Recipes {
    static ALL: LazyLock<Recipes> = LazyLock::new(|| {
        let raw: Raw = serde_json::from_slice(include_bytes!("../tables/recipes.json")).expect("tables/recipes.json 是自己导出的");
        let out = |name: &str, n: u8| item(name).map(|id| Stack::new(id, n));
        let bakes = |l: Vec<(Ing, String, u8, u16)>| l.into_iter().filter_map(|(i, o, n, t)| Some((i.ids(), out(&o, n)?, t))).collect();
        Recipes {
            bench: raw.workbench.iter().filter_map(|(need, o, n)| Some(Bench { need: need.iter().map(|(i, n)| (i.ids(), *n)).collect(), out: out(o, *n)? })).collect(),
            oven: bakes(raw.oven),
            freeze: bakes(raw.freeze),
            fry: bakes(raw.fry),
            microwave: bakes(raw.microwave),
            toast: bakes(raw.toast),
            slice: raw.slice.iter().filter_map(|(i, o, n)| Some((i.ids(), out(o, *n)?))).collect(),
            combine: raw.combine.iter().filter_map(|(l, o, n)| Some((l.iter().map(Ing::ids).collect(), out(o, *n)?))).collect(),
        }
    });
    &ALL
}

/// 这样东西放进去变成什么、要几刻。
pub fn bake(list: &[Bake], id: BlockId) -> Option<(Stack, u16)> {
    list.iter().find(|r| r.0.contains(&id)).map(|r| (r.1.clone(), r.2))
}

pub fn slice(id: BlockId) -> Option<Stack> {
    recipes().slice.iter().find(|r| r.0.contains(&id)).map(|r| r.1.clone())
}
