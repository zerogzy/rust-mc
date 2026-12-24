//! 按原版 `Codec` 的规矩读 json 的小工具。

use crate::block::identifier;
use serde_json::Value;

pub type R<T> = Result<T, String>;

pub fn opt<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    v.get(name)
}

pub fn field<'a>(v: &'a Value, name: &str) -> R<&'a Value> {
    opt(v, name).ok_or_else(|| format!("缺 {name}"))
}

/// `Codec.INT`：小数截掉，超出 int 的只留低 32 位（Gson 的 `LazilyParsedNumber.intValue`）。
pub fn int(v: &Value) -> R<i32> {
    match v {
        Value::Number(n) => Ok(match (n.as_i64(), n.as_u64()) {
            (Some(i), _) => i as i32,
            (_, Some(u)) => u as i32,
            _ => n.as_f64().unwrap_or(0.0) as i64 as i32,
        }),
        _ => Err(format!("{v} 不是数字")),
    }
}

pub fn int_in(v: &Value, name: &str, min: i32, max: i32) -> R<i32> {
    let n = int(field(v, name)?).map_err(|e| format!("{name}：{e}"))?;
    if (min..=max).contains(&n) { Ok(n) } else { Err(format!("{name} 是 {n}，要在 {min}～{max}")) }
}

pub fn int_or(v: &Value, name: &str, default: i32) -> R<i32> {
    opt(v, name).map_or(Ok(default), int)
}

pub fn float(v: &Value) -> R<f32> {
    v.as_f64().map(|f| f as f32).ok_or_else(|| format!("{v} 不是数字"))
}

pub fn float_or(v: &Value, name: &str, default: f32) -> R<f32> {
    opt(v, name).map_or(Ok(default), float)
}

pub fn text(v: &Value) -> R<&str> {
    v.as_str().ok_or_else(|| format!("{v} 不是字符串"))
}

pub fn list<'a>(v: &'a Value, name: &str) -> R<&'a Vec<Value>> {
    field(v, name)?.as_array().ok_or_else(|| format!("{name} 不是列表"))
}

/// 一个 id，补上 `minecraft:`。
pub fn id(v: &Value) -> R<String> {
    let s = text(v)?;
    identifier(s).ok_or_else(|| format!("{s:?} 不是合法的 id"))
}

/// 类型字段，去掉 `minecraft:`；别的命名空间的保持原样。
pub fn kind(v: &Value, name: &str) -> R<String> {
    let full = id(field(v, name)?)?;
    Ok(full.strip_prefix("minecraft:").map(String::from).unwrap_or(full))
}

/// `DimensionType.MIN_Y`、`MAX_Y`、`Y_SIZE`。
pub const MIN_Y: i32 = -2032;
pub const MAX_Y: i32 = 2031;
pub const Y_SIZE: i32 = 4064;
