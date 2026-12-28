//! 导出的表：方块（类、属性、每个状态的外形）和物品。玉米乐事用同样的格式。

use modapi::{BlockProps, Box6, FoodProps, ItemProps, OffsetType, Property, Push, SoundType, Stack, StateView, reg};
use serde::Deserialize;
use std::sync::LazyLock;

pub const NS: &str = "farmersdelight:";

#[derive(Deserialize)]
pub struct Row {
    pub name: String,
    /// 自己的类。
    pub classes: Vec<String>,
    /// 原版的类。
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
    pub push: String,
    pub offset: bool,
    pub ticks: bool,
}

impl Row {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }

    /// 这个状态的 [碰撞, 轮廓, 发光, 挡不挡]。
    pub fn state(&self, s: &StateView) -> [u16; 4] {
        let i = self.props.iter().fold(0, |i, (name, values)| i * values.len() + s.get(name).and_then(|v| values.iter().position(|x| x == v)).unwrap_or(0));
        self.states[if self.states.len() == 1 { 0 } else { i }]
    }

    /// 26.3 的类链：表里是 1.21.1 的名字。
    pub fn chain(&self) -> &'static str {
        let names: Vec<&str> = self
            .vanilla
            .iter()
            .filter(|n| *n != "HayBlock")
            .map(|n| match n.as_str() {
                "BushBlock" => "VegetationBlock",
                "FarmBlock" => "FarmlandBlock",
                n => n,
            })
            .collect();
        Box::leak(names.join(">").into_boxed_str())
    }

    /// 各种方块都一样填的那些；随机刻、流体、引擎类这些各自再加。
    pub fn block_props(&'static self) -> BlockProps {
        let mut p = BlockProps::of().strength(self.hardness, self.resistance).sound(sound(&self.sound)).map_color(self.color).instrument(&self.instrument);
        for (name, values) in &self.props {
            let values: Vec<&'static str> = values.iter().map(String::as_str).collect();
            p = p.prop(Property::of(name, &values));
        }
        if self.states[0][3] == 0 {
            p = p.no_occlusion();
        }
        if self.tool {
            p = p.requires_correct_tool_for_drops();
        }
        if self.lava {
            p = p.ignited_by_lava();
        }
        if self.ticks {
            p = p.random_ticks();
        }
        if self.push == "DESTROY" {
            p = p.push_reaction(Push::Pop);
        }
        if self.offset {
            p = p.offset_type(OffsetType::Xz);
        }
        p
    }
}

fn sound(name: &str) -> SoundType {
    macro_rules! of {
        ($n:literal) => {
            SoundType { break_sound: concat!("block.", $n, ".break"), step: concat!("block.", $n, ".step"), place: concat!("block.", $n, ".place"), hit: concat!("block.", $n, ".hit"), volume: 1.0, pitch: 1.0 }
        };
    }
    match name {
        "air" => SoundType::STONE,
        "bamboo_planks" => of!("bamboo_wood"),
        "cherry_planks" => SoundType::CHERRY_WOOD,
        "crimson_planks" => SoundType::NETHER_WOOD,
        "dirt" => of!("gravel"),
        "grass_block" => of!("grass"),
        "lantern" => of!("lantern"),
        "oak_hanging_sign" => of!("hanging_sign"),
        "oak_planks" => SoundType::WOOD,
        "wheat" => SoundType { break_sound: "block.crop.break", place: "item.crop.plant", ..of!("grass") },
        "white_wool" => SoundType::WOOL,
        other => unreachable!("没认过的声音 {other}"),
    }
}

/// 吃下去的一样效果：名字、刻、等级、概率。
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Bite(pub String, pub i32, pub u8, pub f32);

#[derive(Deserialize)]
pub struct Item {
    pub name: String,
    pub classes: Vec<String>,
    /// 在第几个创造栏。
    pub tab: Option<usize>,
    /// 放下来是哪个方块。
    pub block: Option<String>,
    pub stack: Option<u8>,
    /// 耐久。
    pub damage: Option<u16>,
    /// 用完留下什么。
    pub left: Option<String>,
    /// 堆肥的机会。
    pub compost: Option<f32>,
    /// 当燃料烧几刻。
    pub fuel: Option<u16>,
    #[serde(default)]
    pub effects: Vec<Bite>,
    /// 营养、饱和（不是系数）、随时能吃、吃几秒。
    pub food: Option<(i32, f32, bool, f32)>,
}

impl Item {
    pub fn is(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }

    pub fn props(&self) -> ItemProps {
        let mut p = ItemProps::of();
        if let Some(n) = self.damage {
            p = p.durability(n);
        }
        if let Some(n) = self.stack {
            p = p.stacks_to(n);
        }
        if let Some(l) = &self.left {
            p = p.craft_remainder(l);
        }
        if let Some(n) = self.compost {
            p = p.compostable(n);
        }
        if let Some(n) = self.fuel {
            p = p.cooking_fuel(n);
        }
        if let Some((n, sat, always, secs)) = self.food {
            // 表里是饱和本身，原版的系数 = 饱和 / 营养 / 2
            let f = FoodProps::of(n, if n == 0 { 0.0 } else { sat / n as f32 / 2.0 });
            p = p.food(if always { f.always_edible() } else { f }).consume_seconds(secs);
            if let Some(l) = &self.left {
                p = p.using_converts_to(l);
            }
        }
        p
    }
}

#[derive(Deserialize)]
pub struct Table {
    pub shapes: Vec<Vec<Box6>>,
    pub blocks: Vec<Row>,
    /// 按创造栏的次序。
    pub items: Vec<Item>,
    /// (名字, 图标)。
    pub tabs: Vec<(String, String)>,
}

impl Table {
    pub fn parse(json: &[u8]) -> Self {
        serde_json::from_slice(json).expect("tables/blocks.json 是自己导出的")
    }
}

pub static TABLE: LazyLock<Table> = LazyLock::new(|| Table::parse(include_bytes!("../tables/blocks.json")));

/// 自己的物品，`n` 个。
pub fn st(name: &str, n: u8) -> Option<Stack> {
    Stack::named(&format!("{NS}{name}"), n)
}

/// 自己的方块的默认状态。
pub fn base(name: &str) -> modapi::BlockId {
    reg().default_of(&format!("{NS}{name}")).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 自己的效果（写全的名字）或者原版的。
pub fn effect(name: &str) -> Option<modapi::Effect> {
    modapi::Effect::parse(name)
}

/// 自己的方块名，去掉命名空间；别人的是 None。
pub fn block_name(id: modapi::BlockId) -> Option<&'static str> {
    reg().block(id).name.strip_prefix(NS)
}
