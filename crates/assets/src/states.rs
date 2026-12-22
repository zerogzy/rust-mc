//! 方块状态文件（blockstates/*.json）：状态 → 用哪些模型。

use crate::model::{MISSING_MODEL, strip};
use serde_json::Value;
use world::blocks::Block;

#[derive(Clone)]
pub struct Variant {
    pub model: String,
    pub x: i32,
    pub y: i32,
    pub uvlock: bool,
    pub weight: u32,
}

/// 属性下标 → 允许的值（位集；多方块的 part 能有几百个值）。
type Cond = Vec<(usize, Vec<u64>)>;

pub enum When {
    All(Cond),
    Any(Vec<When>),
    Every(Vec<When>),
}

pub struct BlockStates {
    /// multipart：满足条件的部分全都画；否则只用第一个满足的。
    pub multi: bool,
    pub parts: Vec<(When, Vec<Variant>)>,
}

fn parse_variants(v: &Value) -> Vec<Variant> {
    let one = |v: &Value| Variant {
        model: strip(v["model"].as_str().unwrap_or("")).to_string(),
        x: v["x"].as_i64().unwrap_or(0) as i32,
        y: v["y"].as_i64().unwrap_or(0) as i32,
        uvlock: v["uvlock"].as_bool().unwrap_or(false),
        weight: v["weight"].as_u64().unwrap_or(1) as u32,
    };
    match v {
        Value::Array(a) => a.iter().map(one).collect(),
        o => vec![one(o)],
    }
}

fn cond(b: &Block, k: &str, v: &str) -> Option<(usize, Vec<u64>)> {
    let i = b.props.iter().position(|p| p.name == k)?;
    let (neg, v) = v.strip_prefix('!').map_or((false, v), |s| (true, s));
    let mut m = vec![0u64; b.props[i].values.len().div_ceil(64)];
    for (j, x) in b.props[i].values.iter().enumerate() {
        if v.split('|').any(|a| a == *x) != neg {
            m[j / 64] |= 1 << (j % 64);
        }
    }
    Some((i, m))
}

fn parse_when(b: &Block, v: &Value) -> When {
    let Some(o) = v.as_object() else { return When::All(Vec::new()) };
    let list = |v: &Value| v.as_array().into_iter().flatten().map(|w| parse_when(b, w)).collect();
    if let Some(l) = o.get("OR") {
        return When::Any(list(l));
    }
    if let Some(l) = o.get("AND") {
        return When::Every(list(l));
    }
    When::All(
        o.iter()
            .filter_map(|(k, v)| match v {
                Value::String(s) => cond(b, k, s),
                o => cond(b, k, &o.to_string()),
            })
            .collect(),
    )
}

impl When {
    fn test(&self, vals: &[usize]) -> bool {
        match self {
            When::All(c) => c.iter().all(|(i, m)| m[vals[*i] / 64] >> (vals[*i] % 64) & 1 != 0),
            When::Any(l) => l.iter().any(|w| w.test(vals)),
            When::Every(l) => l.iter().all(|w| w.test(vals)),
        }
    }
}

pub fn parse(b: &Block, v: &Value) -> BlockStates {
    if let Some(list) = v["multipart"].as_array() {
        return BlockStates { multi: true, parts: list.iter().map(|p| (parse_when(b, &p["when"]), parse_variants(&p["apply"]))).collect() };
    }
    let parts = v["variants"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            let c = k.split(',').filter_map(|kv| kv.split_once('=')).filter_map(|(k, v)| cond(b, k, v)).collect();
            (When::All(c), parse_variants(v))
        })
        .collect();
    BlockStates { multi: false, parts }
}

/// 状态 `k`（从方块的第一个状态数起）各属性取的值的下标。
pub fn values_of(b: &Block, k: u32) -> Vec<usize> {
    let mut vals = vec![0usize; b.props.len()];
    let mut rest = k as usize;
    for (v, p) in vals.iter_mut().zip(&b.props).rev() {
        *v = rest % p.values.len();
        rest /= p.values.len();
    }
    vals
}

/// 方块 `b` 的方块状态，`file` 是它的方块状态文件（没有就是 `None`）。模组命名空间的方块照 26.3
/// `ModelManager.createBlockStateToModelDispatch`：没有方块状态文件、或者不是 multipart 而有状态一个变体也没匹配上的，这些状态用
/// 缺失模型（[`MISSING_MODEL`]），写一条含方块 id 的警告（26.3 每个状态写一条 `Missing model for variant`，这里一个方块合成一条）。
/// multipart 一部分也没匹配上的状态照 26.3 什么也不画。原版命名空间的方块照旧：没有文件就不画。
pub fn load(b: &Block, file: Option<&Value>) -> BlockStates {
    let mut bs = parse(b, file.unwrap_or(&Value::Null));
    if !crate::model::from_mod_jar(b.name) || bs.multi {
        return bs;
    }
    let bare = (0..b.count).filter(|&k| bs.matching(&values_of(b, k)).is_empty()).count();
    if bare > 0 {
        match file {
            None => world::log::warn(format!("方块 {} 没有方块状态文件，画成缺失贴图的方块", b.name)),
            Some(_) => world::log::warn(format!("方块 {} 有 {bare} 个状态在方块状态文件里没有模型，画成缺失贴图的方块", b.name)),
        }
        let missing = Variant { model: MISSING_MODEL.to_string(), x: 0, y: 0, uvlock: false, weight: 1 };
        bs.parts.push((When::All(Vec::new()), vec![missing]));
    }
    bs
}

impl BlockStates {
    /// 各属性取这些值时，用到哪几部分。
    pub fn matching(&self, vals: &[usize]) -> Vec<usize> {
        let mut hit = self.parts.iter().enumerate().filter(|(_, (w, _))| w.test(vals)).map(|(i, _)| i);
        if self.multi { hit.collect() } else { hit.next().into_iter().collect() }
    }
}
