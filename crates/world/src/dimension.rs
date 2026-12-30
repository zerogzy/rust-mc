//! 维度类型（openspec 变更 level-identity，design.md D1）。字段、默认值和校验照 26.3
//! `net/minecraft/world/level/dimension/DimensionType.java` 的 `createDirectCodec` 和构造函数。

use crate::{Identifier, LevelHeight};
use levelgen::feature::IntProvider;
use serde_json::Value;

/// `DimensionType.MIN_Y`、`MAX_Y`、`Y_SIZE`。
const MIN_Y: i32 = -2032;
const MAX_Y: i32 = 2031;
const Y_SIZE: i32 = 4064;

/// 主世界的名字 `minecraft:overworld`（`Level.OVERWORLD`，它的维度类型也叫这个）。只查一次驻留表。
pub fn overworld() -> Identifier {
    static ID: std::sync::OnceLock<Identifier> = std::sync::OnceLock::new();
    *ID.get_or_init(|| DimensionType::name("minecraft", "overworld"))
}

/// 天空画成什么样（`DimensionType.Skybox`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Skybox {
    None,
    #[default]
    Overworld,
    End,
}

/// 各个朝向的面多亮（`CardinalLighting.Type`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardinalLight {
    #[default]
    Default,
    Nether,
}

/// 维度类型：世界多高、有没有天空光、时间走不走……
#[derive(Clone, Debug, PartialEq)]
pub struct DimensionType {
    pub id: Identifier,
    pub height: LevelHeight,
    /// 传送门、紫颂果能到的高度。
    pub logical_height: i32,
    pub has_fixed_time: bool,
    pub has_skylight: bool,
    pub has_ceiling: bool,
    pub has_ender_dragon_fight: bool,
    /// 这里走一格等于主世界走几格。
    pub coordinate_scale: f64,
    /// 火在哪些方块上不灭：方块 id，或者 `#` 开头的标签，照写着的存。
    pub infiniburn: Vec<String>,
    pub ambient_light: f32,
    /// 怪物生成处的光照不能超过它取出来的数。
    pub monster_spawn_light_level: IntProvider,
    pub monster_spawn_block_light_limit: i32,
    pub skybox: Skybox,
    pub cardinal_light: CardinalLight,
    /// 环境属性（`EnvironmentAttributeMap`），原样存着，用到哪项解析哪项。
    pub attributes: Value,
    /// 时间线：id，或者 `#` 开头的标签，照写着的存。
    pub timelines: Vec<String>,
    pub default_clock: Option<Identifier>,
}

impl DimensionType {
    /// 高度不对时报错（规矩见 [`LevelHeight::new`]）。不查原版的最高处 2031：`rmc:tall` 到 2047。别的字段和原版主世界一样，没有环境属性和时间线。
    pub fn new(id: Identifier, min_y: i32, height: i32) -> Result<Self, String> {
        let h = LevelHeight::new(min_y, height).map_err(|e| format!("维度类型 {id}：{e}"))?;
        Ok(Self {
            id,
            height: h,
            logical_height: height,
            has_fixed_time: false,
            has_skylight: true,
            has_ceiling: false,
            has_ender_dragon_fight: false,
            coordinate_scale: 1.0,
            infiniburn: vec!["#minecraft:infiniburn_overworld".into()],
            ambient_light: 0.0,
            monster_spawn_light_level: IntProvider::uniform(0, 7),
            monster_spawn_block_light_limit: 0,
            skybox: Skybox::Overworld,
            cardinal_light: CardinalLight::Default,
            attributes: Value::Object(Default::default()),
            timelines: Vec::new(),
            default_clock: Some(Self::name("minecraft", "overworld")),
        })
    }

    /// 读数据包 `dimension_type` 的一份 JSON。报错里有 `id` 和出错的字段；不认识的字段不管。
    ///
    /// 有意不照搬：总高最多 2048（[`LevelHeight::new`]），原版是 4064；该写整数的地方写了 0.5 这样的就报错，原版截掉小数；
    /// `infiniburn`、`timelines`、`default_clock` 里的名字有没有登记不在这里查。
    pub fn from_json(id: Identifier, v: &Value) -> Result<Self, String> {
        Self::read(id, v).map_err(|e| format!("维度类型 {id}：{e}"))
    }

    fn read(id: Identifier, v: &Value) -> Result<Self, String> {
        let int = |k: &str, low: i32, high: i32| {
            // 256.0 也是整数（`Codec.INT`）
            let n = field(v, k)?.as_f64().filter(|n| n.fract() == 0.0 && (low as f64..=high as f64).contains(n)).map(|n| n as i32);
            n.ok_or_else(|| wrong(v, k, &format!("{low} 到 {high} 的整数")))
        };
        let flag = |k: &str| field(v, k)?.as_bool().ok_or_else(|| wrong(v, k, "true 或 false"));
        let float = |k: &str| field(v, k)?.as_f64().ok_or_else(|| wrong(v, k, "数字"));
        let height = LevelHeight::new(int("min_y", MIN_Y, MAX_Y)?, int("height", 16, Y_SIZE)?)?;
        if height.max_y() > MAX_Y {
            return Err(format!("min_y 加 height 是 {}，不能超过 {}", height.end(), MAX_Y + 1));
        }
        let logical_height = int("logical_height", 0, Y_SIZE)?;
        if logical_height > height.height() {
            return Err(format!("logical_height 是 {logical_height}，不能比 height {} 大", height.height()));
        }
        // `Codec.doubleRange(1.0E-5F, 3.0E7)`：下限是从 float 转的
        let coordinate_scale = float("coordinate_scale")?;
        if !(1.0e-5f32 as f64..=3.0e7).contains(&coordinate_scale) {
            return Err(wrong(v, "coordinate_scale", "0.00001 到 30000000 的数字"));
        }
        let light = field(v, "monster_spawn_light_level")?;
        Ok(Self {
            id,
            height,
            logical_height,
            has_fixed_time: optional(v, "has_fixed_time").is_some() && flag("has_fixed_time")?,
            has_skylight: flag("has_skylight")?,
            has_ceiling: flag("has_ceiling")?,
            has_ender_dragon_fight: flag("has_ender_dragon_fight")?,
            coordinate_scale,
            infiniburn: names(v, "infiniburn", field(v, "infiniburn")?)?,
            ambient_light: float("ambient_light")? as f32,
            monster_spawn_light_level: IntProvider::from_json(light, "monster_spawn_light_level", 0, 15).map_err(|e| e.0)?,
            monster_spawn_block_light_limit: int("monster_spawn_block_light_limit", 0, 15)?,
            skybox: one_of(v, "skybox", &[("none", Skybox::None), ("overworld", Skybox::Overworld), ("end", Skybox::End)])?,
            cardinal_light: one_of(v, "cardinal_light", &[("default", CardinalLight::Default), ("nether", CardinalLight::Nether)])?,
            attributes: match optional(v, "attributes") {
                None => Value::Object(Default::default()),
                Some(a) if a.is_object() => a.clone(),
                Some(_) => return Err(wrong(v, "attributes", "对象")),
            },
            timelines: optional(v, "timelines").map_or(Ok(Vec::new()), |t| names(v, "timelines", t))?,
            default_clock: match optional(v, "default_clock") {
                None => None,
                Some(c) => Some(c.as_str().and_then(Identifier::try_parse).ok_or_else(|| wrong(v, "default_clock", "名字"))?),
            },
        })
    }

    /// 原版主世界 `minecraft:overworld`：−64 到 319。
    pub fn overworld() -> Self {
        Self::new(overworld(), -64, 384).expect("原版主世界的高度")
    }

    /// 厚平地、真实地球模组用的 `rmc:tall`：0 到 2047。
    pub fn tall() -> Self {
        Self::new(Self::name("rmc", "tall"), LevelHeight::TALL.min_y(), LevelHeight::TALL.height()).expect("现有世界的高度")
    }

    fn name(ns: &str, path: &str) -> Identifier {
        Identifier::of(ns, path).expect("自带的名字")
    }
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a Value, String> {
    v.get(k).ok_or_else(|| format!("缺字段 {k}"))
}

/// 可以不写的字段；写成 null 和没写一样（`optionalFieldOf`）。
fn optional<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.get(k).filter(|x| !x.is_null())
}

fn wrong(v: &Value, k: &str, want: &str) -> String {
    format!("{k} 应该是{want}：{}", v[k].to_string().chars().take(80).collect::<String>())
}

/// 可以不写的枚举（`StringRepresentable.fromEnum`）。
fn one_of<T: Copy + Default>(v: &Value, k: &str, all: &[(&str, T)]) -> Result<T, String> {
    let Some(s) = optional(v, k) else { return Ok(T::default()) };
    let found = all.iter().find(|(name, _)| s.as_str() == Some(name));
    found.map(|f| f.1).ok_or_else(|| wrong(v, k, &all.iter().map(|a| a.0).collect::<Vec<_>>().join("、")))
}

/// `RegistryCodecs.holderSet`：一个 `#标签`、一个 id，或者一串 id。名字补上命名空间。
fn names(v: &Value, k: &str, set: &Value) -> Result<Vec<String>, String> {
    let id = |s: &Value| Some(Identifier::try_parse(s.as_str()?)?.as_str().to_string());
    let all = match (set, set.as_str().and_then(|s| s.strip_prefix('#'))) {
        (Value::Array(list), _) => list.iter().map(id).collect(),
        (_, Some(tag)) => Identifier::try_parse(tag).map(|t| vec![format!("#{}", t.as_str())]),
        (one, None) => id(one).map(|n| vec![n]),
    };
    all.ok_or_else(|| wrong(v, k, "#标签、id 或者一串 id"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 一份对的，换掉一个字段。
    fn read(k: &str, value: Value) -> Result<DimensionType, String> {
        let mut v = json!({
            "has_skylight": true, "has_ceiling": false, "has_ender_dragon_fight": false, "coordinate_scale": 1.0,
            "min_y": 0, "height": 256, "logical_height": 256, "infiniburn": "#infiniburn_end", "ambient_light": 0,
            "monster_spawn_light_level": 0, "monster_spawn_block_light_limit": 0
        });
        v[k] = value;
        DimensionType::from_json(Identifier::parse("rmc_test:cave").unwrap(), &v)
    }

    #[test]
    fn edges() {
        for (k, good, bad) in [
            ("coordinate_scale", json!(3.0e7), json!(3.0e7 + 1.0)),
            ("coordinate_scale", json!(1.0e-5f32 as f64), json!(9.9e-6)),
            ("monster_spawn_block_light_limit", json!(15), json!(16)),
            ("logical_height", json!(0), json!(-1)),
            ("min_y", json!(-2032), json!(-2048)),
            // 顶上那一格刚好是 2031
            ("min_y", json!(1776), json!(1792)),
            ("height", json!(272), json!(264)),
        ] {
            read(k, good.clone()).unwrap_or_else(|e| panic!("{k} = {good}：{e}"));
            let e = read(k, bad.clone()).expect_err(&format!("{k} = {bad}"));
            assert!(e.contains(k) && e.contains("rmc_test:cave"), "{e}");
        }
    }

    #[test]
    fn wrong_kinds() {
        let range = |a, b| json!({ "type": "minecraft:uniform", "min_inclusive": a, "max_inclusive": b });
        assert_eq!(read("monster_spawn_light_level", range(0, 15)).unwrap().monster_spawn_light_level, IntProvider::uniform(0, 15));
        for (k, bad) in [
            ("monster_spawn_light_level", range(-1, 7)),
            ("monster_spawn_light_level", range(0, 16)),
            ("has_fixed_time", json!("yes")),
            ("min_y", json!(0.5)),
            ("attributes", json!([])),
            ("infiniburn", json!(["#minecraft:a"])),
            ("timelines", json!(3)),
            ("default_clock", json!("A b")),
            ("cardinal_light", json!("end")),
        ] {
            let e = read(k, bad.clone()).expect_err(&format!("{k} = {bad}"));
            assert!(e.contains(k), "{e}");
        }
    }

    #[test]
    fn null_is_absent_and_whole_floats_are_integers() {
        let plain = read("has_skylight", json!(true)).unwrap();
        for k in ["has_fixed_time", "skybox", "cardinal_light", "attributes", "timelines", "default_clock"] {
            assert_eq!(read(k, Value::Null).unwrap_or_else(|e| panic!("{k}：{e}")), plain, "{k}");
        }
        assert!(read("has_ceiling", Value::Null).is_err(), "必填的不行");
        assert_eq!(read("height", json!(256.0)).unwrap(), plain);
        assert_eq!(read("monster_spawn_block_light_limit", json!(7.0)).unwrap().monster_spawn_block_light_limit, 7);
    }

    #[test]
    fn huge_range_is_refused() {
        let wide = json!({ "type": "minecraft:trapezoid", "min": -2_000_000_000, "max": 2_000_000_000, "plateau": 0 });
        assert!(read("monster_spawn_light_level", wide).is_err());
    }

    #[test]
    fn holder_sets() {
        let got = |set| read("infiniburn", set).unwrap().infiniburn;
        assert_eq!(got(json!("#infiniburn_end")), ["#minecraft:infiniburn_end"], "补上命名空间");
        assert_eq!(got(json!("magma_block")), ["minecraft:magma_block"]);
        assert_eq!(got(json!(["netherrack", "a:b"])), ["minecraft:netherrack", "a:b"]);
        assert!(got(json!([])).is_empty());
    }
}
