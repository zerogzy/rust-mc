//! 方块状态文件（blockstates/*.json）：状态 → 用哪些模型。

use crate::model::{MISSING_MODEL, strip, valid_id};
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
    /// 这几个状态（按 [`values_of`] 的编号，`strides` 是各属性的步长；`set` 是位集）。照 26.3 逐个状态分配变体时用。
    States { strides: Vec<usize>, set: Vec<u64> },
}

pub struct BlockStates {
    /// multipart：满足条件的部分全都画；否则只用第一个满足的。
    pub multi: bool,
    pub parts: Vec<(When, Vec<Variant>)>,
    /// `multi` 时前面这几部分是 `variants` 分到的（模组方块的文件 `variants`、`multipart` 都写了时，[`strict`]）：用到它们的状态
    /// 照 26.3 按单个变体画（`WeightedVariants`，不按 `MultiPartModel` 先取 `nextLong`），见 [`BlockStates::multi_at`]。
    pub variant_parts: usize,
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
            When::States { strides, set } => {
                let k: usize = vals.iter().zip(strides).map(|(v, s)| v * s).sum();
                set[k / 64] >> (k % 64) & 1 != 0
            }
        }
    }
}

pub fn parse(b: &Block, v: &Value) -> BlockStates {
    if let Some(list) = v["multipart"].as_array() {
        return BlockStates { multi: true, variant_parts: 0, parts: list.iter().map(|p| (parse_when(b, &p["when"]), parse_variants(&p["apply"]))).collect() };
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
    BlockStates { multi: false, variant_parts: 0, parts }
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

/// 方块 `b` 的方块状态，`file` 是它的方块状态文件的内容（没有就是 `None`）。模组命名空间的方块照 26.3：
/// - 文件按 `BlockStateModelDispatcher.CODEC` 和 `instantiate` 读（[`strict`]）：json 坏了、既没有 `variants` 也没有
///   `multipart`、变体体或 multipart 条件写法不对的，整个文件不收（`BlockStateModelLoader` 记错误）；变体键里有不认识的属性或值、
///   和前面的变体重叠的，只影响这个变体，写警告（`SimpleModelSelectors.instantiate`）。
/// - 没有文件、文件不收、或者不是 multipart 而有状态一个变体也没匹配上的，这些状态用缺失模型（[`MISSING_MODEL`]），写一条含
///   方块 id 的警告（`ModelManager.createBlockStateToModelDispatch` 每个状态写一条 `Missing model for variant`，这里一个方块
///   合成一条）。multipart 一部分也没匹配上的状态照 26.3 什么也不画。
///
/// 原版命名空间的方块照旧：没有文件就不画。
pub fn load(b: &Block, file: Option<&[u8]>) -> BlockStates {
    if !crate::model::from_mod_jar(b.name) {
        return parse(b, &file.map_or(Value::Null, crate::bake::parse_json));
    }
    let (mut bs, why) = match file.map(|f| strict(b, &crate::bake::parse_json(f), &variant_order(f))) {
        None => (BlockStates { multi: false, variant_parts: 0, parts: Vec::new() }, "没有方块状态文件".to_string()),
        Some(Err(e)) => {
            world::log::warn(format!("方块 {} 的方块状态文件不对（{e}），整个不用", b.name));
            (BlockStates { multi: false, variant_parts: 0, parts: Vec::new() }, "的方块状态文件不能用".to_string())
        }
        Some(Ok(bs)) => (bs, String::new()),
    };
    if bs.multi {
        return bs;
    }
    let bare = (0..b.count).filter(|&k| bs.matching(&values_of(b, k)).is_empty()).count();
    if bare > 0 {
        match why.is_empty() {
            true => world::log::warn(format!("方块 {} 有 {bare} 个状态在方块状态文件里没有模型，画成缺失贴图的方块", b.name)),
            false => world::log::warn(format!("方块 {} {why}，画成缺失贴图的方块", b.name)),
        }
        let missing = Variant { model: MISSING_MODEL.to_string(), x: 0, y: 0, uvlock: false, weight: 1 };
        bs.parts.push((When::All(Vec::new()), vec![missing]));
    }
    bs
}

/// 方块状态文件里 `variants` 各键在文件里的顺序（26.3 按文件顺序分配变体；`serde_json` 的对象按键排序）。重复的键记第一次
/// 出现的位置（Gson `JsonObject` 后写的值覆盖前写的、位置不变；值由调用方从 `Value` 里取，也是后写的）。读不出来时是空的。
fn variant_order(bytes: &[u8]) -> Vec<String> {
    use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
    struct Keys(Vec<String>);
    impl<'de> serde::Deserialize<'de> for Keys {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Keys;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("对象")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Keys, A::Error> {
                    let mut out: Vec<String> = Vec::new();
                    while let Some(k) = m.next_key::<String>()? {
                        m.next_value::<IgnoredAny>()?;
                        if !out.contains(&k) {
                            out.push(k);
                        }
                    }
                    Ok(Keys(out))
                }
            }
            d.deserialize_map(V)
        }
    }
    struct Top(Vec<String>);
    impl<'de> serde::Deserialize<'de> for Top {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Top;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("对象")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Top, A::Error> {
                    let mut out = Vec::new();
                    while let Some(k) = m.next_key::<String>()? {
                        if k == "variants" {
                            out = m.next_value::<Option<Keys>>()?.map_or(Vec::new(), |k| k.0);
                        } else {
                            m.next_value::<IgnoredAny>()?;
                        }
                    }
                    Ok(Top(out))
                }
            }
            d.deserialize_map(V)
        }
    }
    serde_json::from_slice::<Top>(modjar::strip_bom(bytes)).map_or(Vec::new(), |t| t.0)
}

/// 照 26.3 `BlockStateModel.Unbaked.CODEC` 读一个变体体：单个变体（`Variant.CODEC`），或者非空的带权重列表（`weight` 是正整数，
/// 加起来不超过 `int`，`WeightedList`）。`model` 是合法的 id，`x`、`y`、`z` 是 `Quadrant`（模 360 后是 0、90、180、270），`uvlock`
/// 是布尔。不合格返回 `Err`（整个文件不收）。`z` 旋转本项目还没有：写了不是 0 的照样收，写一条警告（已知偏差）。
fn strict_variants(b: &Block, v: &Value) -> Result<Vec<Variant>, String> {
    let one = |v: &Value, list: bool| -> Result<Variant, String> {
        let o = v.as_object().ok_or_else(|| format!("变体 {v} 不是对象"))?;
        let model = o.get("model").ok_or("变体没有 model")?.as_str().ok_or("变体的 model 不是字符串")?;
        if !valid_id(model) {
            return Err(format!("model {model} 不是合法的 id"));
        }
        let quad = |k: &str| -> Result<i32, String> {
            match o.get(k) {
                None | Some(Value::Null) => Ok(0),
                Some(x) => crate::bake::java_int(x).map(|d| d.rem_euclid(360)).filter(|d| d % 90 == 0).ok_or_else(|| format!("旋转 {k} = {x} 不是 0、90、180、270")),
            }
        };
        let (x, y, z) = (quad("x")?, quad("y")?, quad("z")?);
        if z != 0 {
            world::log::warn(format!("方块 {} 的方块状态文件用了 z 旋转（模型 {model}），本项目还不支持，按 0 画", b.name));
        }
        let uvlock = match o.get("uvlock") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(u)) => *u,
            Some(u) => return Err(format!("uvlock {u} 不是布尔")),
        };
        let weight = match o.get("weight") {
            Some(w) if list && !w.is_null() => crate::bake::java_int(w).filter(|&n| n > 0).ok_or_else(|| format!("weight {w} 不是正整数"))? as u32,
            _ => 1,
        };
        Ok(Variant { model: strip(model).to_string(), x, y, uvlock, weight })
    };
    match v {
        Value::Array(a) if a.is_empty() => Err("变体列表是空的".into()),
        Value::Array(a) => {
            let l = a.iter().map(|x| one(x, true)).collect::<Result<Vec<_>, _>>()?;
            if l.iter().map(|v| v.weight as u64).sum::<u64>() > i32::MAX as u64 {
                return Err("变体的权重加起来超过 2147483647".into());
            }
            Ok(l)
        }
        v => one(v, false).map(|v| vec![v]),
    }
}

/// 照 26.3 `Condition.CODEC` 和 `instantiate` 读 multipart 的 `when`：`{"AND": [...]}`、`{"OR": [...]}`（只有这一个键），或者非空的
/// 属性 → 值；值是字符串（`|` 分开的几项，每项可以带 `!` 取反，满足其中一项就行）、整数或布尔。属性或值不认识、空项、写法不对的
/// 返回 `Err`（整个文件不收）。
fn strict_when(b: &Block, v: &Value) -> Result<When, String> {
    let o = v.as_object().ok_or_else(|| format!("条件 {v} 不是对象"))?;
    if o.keys().any(|k| k == "AND" || k == "OR") {
        let [(k, l)] = o.iter().collect::<Vec<_>>()[..] else { return Err("AND、OR 的条件只能有一个键".into()) };
        let l = l.as_array().ok_or_else(|| format!("{k} 不是列表"))?.iter().map(|w| strict_when(b, w)).collect::<Result<Vec<_>, _>>()?;
        return Ok(if k == "AND" { When::Every(l) } else { When::Any(l) });
    }
    if o.is_empty() {
        return Err("条件是空的".into());
    }
    let mut c = Vec::new();
    for (k, x) in o {
        let text = match x {
            Value::String(t) => t.clone(),
            Value::Bool(t) => t.to_string(),
            // Codec.INT（JsonOps 的字符串不收数）
            Value::Number(_) => crate::bake::java_int(x).map(|n| n.to_string()).ok_or_else(|| format!("条件 {k} 的值 {x} 不对"))?,
            x => return Err(format!("条件 {k} 的值 {x} 不对")),
        };
        let terms: Vec<(&str, bool)> = text.split('|').map(|t| t.strip_prefix('!').map_or((t, false), |t| (t, true))).collect();
        if terms.iter().any(|(t, _)| t.is_empty()) {
            return Err(format!("条件 {k} 的值“{text}”有空项"));
        }
        let i = b.props.iter().position(|p| p.name == k).ok_or_else(|| format!("不认识的属性 {k}"))?;
        let values = &b.props[i].values;
        let mut want = Vec::new();
        for (t, neg) in terms {
            let j = values.iter().position(|x| *x == t).ok_or_else(|| format!("属性 {k} 没有值 {t}"))?;
            want.push((j, neg));
        }
        let mut m = vec![0u64; values.len().div_ceil(64)];
        for j in 0..values.len() {
            if want.iter().any(|&(w, neg)| (w == j) != neg) {
                m[j / 64] |= 1 << (j % 64);
            }
        }
        c.push((i, m));
    }
    Ok(When::All(c))
}

/// 照 26.3 读模组方块的方块状态文件（`BlockStateModelDispatcher` 的 `CODEC` 和 `instantiate`）：`Err` = 整个文件不收。`order` 是
/// `variants` 各键在文件里的顺序（[`variant_order`]）。
/// - `variants` 按文件顺序逐个分配（`SimpleModelSelectors.instantiate`）：键里有不认识的属性或值的只跳过这个变体，写警告；一个
///   状态已经分给前面的变体时归这个变体，这个变体剩下的状态不再分，写警告（`Overlapping definition`，异常在这个变体的 try 里）。
///   已知偏差：状态按本项目的编号顺序走（属性按登记顺序、默认值排第一），26.3 按 `getPossibleValues`（属性按名字排、值按声明
///   顺序）；两边顺序不同时，重叠后不再分的是哪些状态会不一样。只有写坏了的文件才会重叠。
/// - `multipart` 的部分画在 `variants` 没分到的状态上（`putIfAbsent`）。
fn strict(b: &Block, v: &Value, order: &[String]) -> Result<BlockStates, String> {
    let variants = match v.get("variants") {
        None | Some(Value::Null) => None,
        Some(Value::Object(o)) if !o.is_empty() => Some(o),
        Some(_) => return Err("variants 不是非空的对象".into()),
    };
    let multipart = match v.get("multipart") {
        None | Some(Value::Null) => None,
        Some(Value::Array(a)) if !a.is_empty() => Some(a),
        Some(_) => return Err("multipart 不是非空的列表".into()),
    };
    if variants.is_none() && multipart.is_none() {
        return Err("既没有 variants 也没有 multipart".into());
    }
    // 先整个过一遍 codec：变体体、multipart 的 apply 和 when 的写法
    let mut keyed: Vec<(&str, Vec<Variant>)> = Vec::new();
    if let Some(o) = variants {
        let mut keys: Vec<&str> = order.iter().map(String::as_str).filter(|k| o.contains_key(*k)).collect();
        keys.extend(o.keys().map(String::as_str).filter(|k| !keys.contains(k)).collect::<Vec<_>>());
        for k in keys {
            keyed.push((k, strict_variants(b, &o[k]).map_err(|e| format!("变体“{k}”：{e}"))?));
        }
    }
    let mut selectors = Vec::new();
    for p in multipart.into_iter().flatten() {
        let p = p.as_object().ok_or("multipart 的一项不是对象")?;
        let apply = strict_variants(b, p.get("apply").ok_or("multipart 的一项没有 apply")?)?;
        let when = match p.get("when") {
            None | Some(Value::Null) => None,
            Some(w) => Some(strict_when(b, w)?),
        };
        selectors.push((when, apply));
    }
    let mut strides = vec![1usize; b.props.len()];
    for i in (0..b.props.len().saturating_sub(1)).rev() {
        strides[i] = strides[i + 1] * b.props[i + 1].values.len();
    }
    let n = b.count as usize;
    let mut owner: Vec<Option<usize>> = vec![None; n];
    for (vi, (key, _)) in keyed.iter().enumerate() {
        // VariantSelector.predicate：逗号分开，每段在第一个 = 断开；空段不管；同一属性写两次后写的算；属性名不认识、没有值、值不认识的
        // 整个变体跳过
        let mut want: Vec<(usize, usize)> = Vec::new();
        let mut bad = None;
        for piece in key.split(',') {
            let (name, value) = piece.split_once('=').map_or((piece, None), |(n, v)| (n, Some(v)));
            let prop = b.props.iter().position(|p| p.name == name);
            match (prop, value) {
                (Some(i), Some(value)) => match b.props[i].values.iter().position(|x| *x == value) {
                    Some(j) => {
                        want.retain(|&(p, _)| p != i);
                        want.push((i, j));
                    }
                    None => bad = Some(format!("属性 {name} 没有值 {value}")),
                },
                _ if name.is_empty() => {}
                _ => bad = Some(format!("不认识的属性 {name}")),
            }
            if bad.is_some() {
                break;
            }
        }
        if let Some(e) = bad {
            world::log::warn(format!("方块 {} 的方块状态文件里变体“{key}”不对（{e}），跳过", b.name));
            continue;
        }
        for k in 0..n {
            // 第 k 个状态第 i 个属性的值（同 values_of，不分配）
            if !want.iter().all(|&(i, j)| k / strides[i] % b.props[i].values.len() == j) {
                continue;
            }
            let before = owner[k].replace(vi);
            if before.is_some() {
                world::log::warn(format!("方块 {} 的方块状态文件里变体“{key}”和前面的变体重叠（第 {k} 个状态），这个变体剩下的状态不分", b.name));
                break;
            }
        }
    }
    // 每个变体分到的状态、没分到的状态，扫一遍建位集
    let words = n.div_ceil(64);
    let mut sets: Vec<Vec<u64>> = vec![Vec::new(); keyed.len()];
    let mut free = vec![0u64; words];
    let mut any_free = false;
    for (k, o) in owner.iter().enumerate() {
        let set = match o {
            Some(vi) => &mut sets[*vi],
            None => {
                any_free = true;
                &mut free
            }
        };
        if set.is_empty() {
            set.resize(words, 0);
        }
        set[k / 64] |= 1 << (k % 64);
    }
    let mut parts: Vec<(When, Vec<Variant>)> = Vec::new();
    for ((_, list), set) in keyed.into_iter().zip(sets) {
        if !set.is_empty() {
            parts.push((When::States { strides: strides.clone(), set }, list));
        }
    }
    let variant_parts = parts.len();
    if selectors.is_empty() || !any_free {
        return Ok(BlockStates { multi: false, variant_parts: 0, parts });
    }
    for (when, apply) in selectors {
        let when = when.unwrap_or(When::All(Vec::new()));
        let when = if variant_parts > 0 { When::Every(vec![when, When::States { strides: strides.clone(), set: free.clone() }]) } else { when };
        parts.push((when, apply));
    }
    Ok(BlockStates { multi: true, variant_parts, parts })
}

impl BlockStates {
    /// 各属性取这些值时，用到哪几部分。
    pub fn matching(&self, vals: &[usize]) -> Vec<usize> {
        let mut hit = self.parts.iter().enumerate().filter(|(_, (w, _))| w.test(vals)).map(|(i, _)| i);
        if self.multi { hit.collect() } else { hit.next().into_iter().collect() }
    }

    /// 用到部分 `hit`（[`BlockStates::matching`] 的结果）的状态是不是按 multipart 画：变体分到的状态不是。
    pub fn multi_at(&self, hit: &[usize]) -> bool {
        self.multi && !hit.first().is_some_and(|&i| i < self.variant_parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 照 26.3 `VariantSelector.predicate` / `BlockStateModelDispatcher.instantiate` 读变体（统一审查第 2 轮 A14、第 3 轮 A18）。
    #[test]
    fn strict_like_26_3() {
        let r = world::reg();
        let b = r.find("oak_log").expect("有 oak_log");
        let m = serde_json::json!({ "model": "block/oak_log" });
        let v = |pairs: &[&str]| serde_json::json!({ "variants": pairs.iter().map(|k| (k.to_string(), m.clone())).collect::<serde_json::Map<_, _>>() });
        let st = |pairs: &[&str]| strict(b, &v(pairs), &pairs.iter().map(|k| k.to_string()).collect::<Vec<_>>());
        assert_eq!(st(&["axis=x", "axis=y", "axis=z"]).map(|s| s.parts.len()), Ok(3));
        let log = world::log::Capture::start();
        // 不认识的属性、不认识的值、只有属性名没有值：只跳过那个变体
        assert_eq!(st(&["axis=x", "facing=north", "axis=w", "axis"]).map(|s| s.parts.len()), Ok(1));
        assert_eq!(log.lines().iter().filter(|l| l.contains("oak_log") && l.contains("跳过")).count(), 3, "{:#?}", log.lines());
        // 空段不管
        assert_eq!(st(&["axis=x,", "axis=y"]).map(|s| s.parts.len()), Ok(2));
        assert!(strict(b, &serde_json::json!({ "variants": {} }), &[]).is_err());
        assert!(strict(b, &serde_json::json!({}), &[]).is_err());
    }

    /// 状态 `axis=<a>` 分到第几部分（oak_log 只有 axis 一个属性）。
    fn part_of(bs: &BlockStates, b: &Block, a: &str) -> Vec<usize> {
        let j = b.props[0].values.iter().position(|x| *x == a).unwrap();
        bs.matching(&[j])
    }

    /// 两个变体匹配到同一个状态（26.3 `Overlapping definition` 在这个变体的 try 里）：冲突的状态归后面的变体，这个变体剩下的状态
    /// 不分，写一条警告，文件照样用；按文件里的顺序分（统一审查第 3 轮 A18）。
    #[test]
    fn overlapping_variants_like_26_3() {
        let r = world::reg();
        let b = r.find("oak_log").expect("有 oak_log");
        assert_eq!(b.props.len(), 1);
        let file = br#"{"variants": {"": {"model": "block/a"}, "axis=x": {"model": "block/b"}}}"#;
        let log = world::log::Capture::start();
        let bs = load_as_mod(b, file);
        let model = |a: &str| part_of(&bs, b, a).iter().map(|&i| bs.parts[i].1[0].model.clone()).collect::<Vec<_>>();
        assert_eq!((model("x"), model("y"), model("z")), (vec!["block/b".to_string()], vec!["block/a".to_string()], vec!["block/a".to_string()]));
        assert_eq!(log.lines().iter().filter(|l| l.contains("重叠")).count(), 1, "{:#?}", log.lines());
        // 反过来写：axis=x 先分到 b；"" 按状态顺序走（本项目 oak_log 的 axis 是 y、x、z，默认值排第一），y 归 a，在 x 上冲突
        // （x 归 a），z 不再分
        assert_eq!(b.props[0].values, ["y", "x", "z"]);
        let file = br#"{"variants": {"axis=x": {"model": "block/b"}, "": {"model": "block/a"}}}"#;
        let bs = load_as_mod(b, file);
        let model = |a: &str| part_of(&bs, b, a).iter().map(|&i| bs.parts[i].1[0].model.clone()).collect::<Vec<_>>();
        assert_eq!((model("x"), model("y")), (vec!["block/a".to_string()], vec!["block/a".to_string()]));
        assert_eq!(model("z"), vec![MISSING_MODEL.to_string()]);
        // 同一属性写两次：后写的算
        let file = br#"{"variants": {"axis=x,axis=y": {"model": "block/a"}}}"#;
        let bs = load_as_mod(b, file);
        let model = |a: &str| part_of(&bs, b, a).iter().map(|&i| bs.parts[i].1[0].model.clone()).collect::<Vec<_>>();
        assert_eq!(model("y"), vec!["block/a".to_string()]);
    }

    /// 测试用：把 `b` 当模组方块读它的方块状态文件（[`load`] 只对模组命名空间的方块这样读）。
    fn load_as_mod(b: &Block, file: &[u8]) -> BlockStates {
        let bs = strict(b, &crate::bake::parse_json(file), &variant_order(file)).expect("文件应能用");
        // 同 load：没分到的状态补缺失模型
        let mut bs = bs;
        if !bs.multi && (0..b.count).any(|k| bs.matching(&values_of(b, k)).is_empty()) {
            bs.parts.push((When::All(Vec::new()), vec![Variant { model: MISSING_MODEL.to_string(), x: 0, y: 0, uvlock: false, weight: 1 }]));
        }
        bs
    }

    /// 变体体照 26.3 `BlockStateModel.Unbaked.CODEC` 校验，不合格的整个文件不收（统一审查第 3 轮 A19）。
    #[test]
    fn variant_bodies_checked() {
        let r = world::reg();
        let b = r.find("oak_log").expect("有 oak_log");
        let st = |body: serde_json::Value| strict(b, &serde_json::json!({ "variants": { "": body } }), &[]);
        let ok = |body: serde_json::Value| st(body.clone()).unwrap_or_else(|e| panic!("{body} 应能用：{e}"));
        ok(serde_json::json!({ "model": "block/a", "x": 450, "y": -90, "uvlock": true }));
        assert_eq!(ok(serde_json::json!({ "model": "block/a", "x": 450 })).parts[0].1[0].x, 90);
        ok(serde_json::json!([{ "model": "block/a", "weight": 3 }, { "model": "minecraft:block/b" }]));
        // 单个变体的 weight 不看
        ok(serde_json::json!({ "model": "block/a", "weight": 0 }));
        for bad in [
            serde_json::json!([]),
            serde_json::json!({ "x": 90 }),
            serde_json::json!({ "model": 5 }),
            serde_json::json!({ "model": "Bad Id" }),
            serde_json::json!({ "model": "block/a", "x": 45 }),
            serde_json::json!({ "model": "block/a", "y": "90" }),
            serde_json::json!({ "model": "block/a", "uvlock": 1 }),
            serde_json::json!([{ "model": "block/a", "weight": 0 }]),
            serde_json::json!([{ "model": "block/a", "weight": -1 }]),
            serde_json::json!([{ "model": "block/a", "weight": 2147483647 }, { "model": "block/a", "weight": 2 }]),
            serde_json::json!("block/a"),
        ] {
            assert!(st(bad.clone()).is_err(), "{bad} 应整个不收");
        }
        // multipart 的 apply 也一样
        assert!(strict(b, &serde_json::json!({ "multipart": [{ "apply": [] }] }), &[]).is_err());
    }

    /// multipart 的 when 照 26.3 `Condition.CODEC` 和 `KeyValueCondition.instantiate`（统一审查第 3 轮 A20）。
    #[test]
    fn multipart_conditions_like_26_3() {
        let r = world::reg();
        let b = r.find("oak_log").expect("有 oak_log");
        let mp = |when: serde_json::Value| strict(b, &serde_json::json!({ "multipart": [{ "when": when, "apply": { "model": "block/a" } }] }), &[]);
        let drawn = |when: serde_json::Value| {
            let bs = mp(when.clone()).unwrap_or_else(|e| panic!("{when} 应能用：{e}"));
            ["x", "y", "z"].into_iter().filter(|a| !part_of(&bs, b, a).is_empty()).collect::<Vec<_>>()
        };
        assert_eq!(drawn(serde_json::json!({ "axis": "x|z" })), ["x", "z"]);
        // 每项各自取反，满足一项就行：!x|x 总是满足
        assert_eq!(drawn(serde_json::json!({ "axis": "!x|x" })), ["x", "y", "z"]);
        assert_eq!(drawn(serde_json::json!({ "axis": "!x" })), ["y", "z"]);
        assert_eq!(drawn(serde_json::json!({ "OR": [{ "axis": "x" }, { "axis": "y" }] })), ["x", "y"]);
        assert_eq!(drawn(serde_json::json!({ "AND": [] })), ["x", "y", "z"]);
        for bad in [
            serde_json::json!({}),
            serde_json::json!({ "facing": "north" }),
            serde_json::json!({ "axis": "w" }),
            serde_json::json!({ "axis": "x||y" }),
            serde_json::json!({ "axis": "" }),
            serde_json::json!({ "axis": ["x"] }),
            serde_json::json!({ "OR": [{ "axis": "x" }], "axis": "y" }),
            serde_json::json!({ "OR": { "axis": "x" } }),
            serde_json::json!("axis=x"),
        ] {
            assert!(mp(bad.clone()).is_err(), "{bad} 应整个不收");
        }
    }

    /// variants 和 multipart 都写了：multipart 画在 variants 没分到的状态上（26.3 `putIfAbsent`）。
    #[test]
    fn variants_then_multipart() {
        let r = world::reg();
        let b = r.find("oak_log").expect("有 oak_log");
        let file = br#"{"variants": {"axis=x": {"model": "block/a"}}, "multipart": [{"apply": {"model": "block/b"}}]}"#;
        let bs = strict(b, &crate::bake::parse_json(file), &variant_order(file)).expect("应能用");
        let model = |a: &str| part_of(&bs, b, a).iter().map(|&i| bs.parts[i].1[0].model.clone()).collect::<Vec<_>>();
        assert_eq!((model("x"), model("y")), (vec!["block/a".to_string()], vec!["block/b".to_string()]));
        // 变体分到的状态按单个变体画（26.3 WeightedVariants），没分到的按 multipart 画（统一审查第 4 轮 A24）
        assert!(!bs.multi_at(&part_of(&bs, b, "x")) && bs.multi_at(&part_of(&bs, b, "y")));
        // 变体把状态全分完了：multipart 用不上，整个方块按单个变体画
        let file = br#"{"variants": {"": {"model": "block/a"}}, "multipart": [{"apply": {"model": "block/b"}}]}"#;
        let bs = strict(b, &crate::bake::parse_json(file), &variant_order(file)).expect("应能用");
        assert!(["x", "y", "z"].iter().all(|a| !bs.multi_at(&part_of(&bs, b, a))));
        assert_eq!(bs.parts.len(), 1);
    }
}
