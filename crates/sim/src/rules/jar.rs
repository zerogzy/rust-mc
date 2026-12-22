//! 模组 jar 里的数据转成规则表的内部写法（design.md D9）：`data/<ns>/recipe/` 的 `crafting_shaped`、`crafting_shapeless`，
//! `data/<ns>/loot_table/blocks/` 的方块战利品表，`data/<ns>/tags/item/` 的物品标签。格式照 26.3：
//! - 配方：`ShapedRecipe`、`ShapelessRecipe` 的 codec；材料（`Ingredient`）是 id、`#标签` 或 id 的列表；产出 `{id, count}`；
//!   `category` 缺省 `misc`，`group` 缺省空。材料或产出的物品不存在时整条配方不加载（26.3 解析失败，记错误跳过）。
//! - 战利品表：只认 `minecraft:item` 条目和 `minecraft:match_tool` 条件；`match_tool` 的谓词照 `ItemPredicate` 的 codec
//!   只认 `items`、`count`、`components`、`predicates`，其余键忽略。用了不支持的写法的表不掉东西，写一条警告。
//! - 物品标签：照 `TagLoader`，`replace`、`#引用`、`required`。

use serde_json::{Map, Value, json};
use world::blocks::reg;
use world::log::warn;

/// 去掉 `minecraft:`：规则表内部的原版名字、标签名都是短的。
fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn parse(bytes: &[u8], what: &str, jar: &str) -> Option<Value> {
    match serde_json::from_slice(modjar::strip_bom(bytes)) {
        Ok(v) => Some(v),
        Err(e) => {
            warn(format!("{what} 读不出来（{jar}）：{e}"));
            None
        }
    }
}

/// 把 jar 里的数据并进规则表的 json `j`（`tags`、`shaped`、`loose`、`loot`）。
pub(super) fn merge(j: &mut Value, jars: &modjar::Jars) {
    item_tags(j, jars);
    recipes(j, jars);
    loot(j, jars);
}

/// 物品标签：按文件顺序，`replace` 为真时换掉之前的；条目是 id 或 `#标签`（展开成现有的成员）；必需的条目找不到时
/// 这个文件不加载，写一条含标签名和缺的条目的错误。
fn item_tags(j: &mut Value, jars: &modjar::Jars) {
    let r = reg();
    for f in jars.data_files("tags/item") {
        let name = format!("{}:{}", f.namespace, f.path);
        let Some(v) = parse(&f.bytes, &format!("物品标签 {name}"), &f.jar) else { continue };
        let key = short(&name).to_string();
        let mut add: Vec<Value> = Vec::new();
        let mut missing = Vec::new();
        for e in v["values"].as_array().into_iter().flatten() {
            let (s, required) = match e {
                Value::String(s) => (s.as_str(), true),
                Value::Object(m) => (m.get("id").and_then(Value::as_str).unwrap_or(""), m.get("required").and_then(Value::as_bool).unwrap_or(true)),
                _ => continue,
            };
            match s.strip_prefix('#') {
                Some(t) => match j["tags"].get(short(t)).and_then(Value::as_array) {
                    Some(l) => add.extend(l.iter().cloned()),
                    None if required => missing.push(s.to_string()),
                    None => {}
                },
                None => match r.item(s) {
                    Some(_) => add.push(Value::String(s.to_string())),
                    None if required => missing.push(s.to_string()),
                    None => {}
                },
            }
        }
        if !missing.is_empty() {
            warn(format!("物品标签 {name} 不加载：缺了这些条目：{}", missing.join(", ")));
            continue;
        }
        let tags = j["tags"].as_object_mut().expect("规则表没有 tags");
        let list = tags.entry(key).or_insert_with(|| Value::Array(Vec::new()));
        if v["replace"].as_bool() == Some(true) {
            *list = Value::Array(Vec::new());
        }
        let a = list.as_array_mut().expect("标签不是列表");
        for x in add {
            if !a.contains(&x) {
                a.push(x);
            }
        }
    }
}

/// 一条配方为什么不加载。
enum Fail {
    /// 用到本项目砍掉的原版物品（`minecraft:` 命名空间、注册表里没有）：不写警告（design.md D9）。
    Cut,
    /// 写法不支持、别的命名空间的物品找不到：写警告。
    Bad(String),
}

impl From<&str> for Fail {
    fn from(s: &str) -> Self {
        Fail::Bad(s.to_string())
    }
}

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail::Bad(s)
    }
}

/// 物品 `id` 找不到时：原版命名空间的当作砍掉的。
fn missing_item(id: &str, what: &str) -> Fail {
    if id.contains(':') && !id.starts_with("minecraft:") { Fail::Bad(format!("{what} {id} 不存在")) } else { Fail::Cut }
}

/// 一个材料（26.3 `Ingredient`）转成内部写法：`a|b`、`#短标签名`。认不出的返回 Err（缺的 id 或标签）。
fn ingredient(j: &Value, v: &Value) -> Result<String, Fail> {
    let one = |s: &str| -> Result<String, Fail> {
        match s.strip_prefix('#') {
            Some(t) if j["tags"].get(short(t)).is_some() => Ok(format!("#{}", short(t))),
            Some(_) => Err(format!("标签 {s} 不存在").into()),
            None if reg().item(s).is_some() => Ok(s.to_string()),
            None => Err(missing_item(s, "物品")),
        }
    };
    match v {
        Value::String(s) => one(s),
        Value::Array(l) if !l.is_empty() => l.iter().map(|x| x.as_str().ok_or_else(|| Fail::from(format!("材料写法 {x} 不认识"))).and_then(one)).collect::<Result<Vec<_>, _>>().map(|l| l.join("|")),
        v => Err(format!("材料写法 {v} 不认识").into()),
    }
}

/// 产出（`ItemStackTemplate`）：`{id, count}`；带 `components` 的不支持。
fn result(v: &Value) -> Result<(String, u64), Fail> {
    let id = v["id"].as_str().ok_or("产出没有 id")?;
    if reg().item(id).is_none() {
        return Err(missing_item(id, "产出的物品"));
    }
    if v.get("components").is_some_and(|c| c.as_object().is_none_or(|m| !m.is_empty())) {
        return Err("产出带 components".into());
    }
    Ok((id.to_string(), v["count"].as_u64().unwrap_or(1)))
}

fn recipes(j: &mut Value, jars: &modjar::Jars) {
    for f in jars.data_files("recipe") {
        let name = format!("{}:{}", f.namespace, f.path);
        let Some(v) = parse(&f.bytes, &format!("配方 {name}"), &f.jar) else { continue };
        let ty = v["type"].as_str().unwrap_or("");
        let page = v["category"].as_str().unwrap_or("misc").to_string();
        let group = v["group"].as_str().unwrap_or("").to_string();
        let made = match ty {
            "minecraft:crafting_shaped" => shaped(j, &v).map(|(w, key, out, n)| ("shaped", json!([w, key, out, n, page, group]))),
            "minecraft:crafting_shapeless" => shapeless(j, &v).map(|(key, out, n)| ("loose", json!([key, out, n, page, group]))),
            _ => {
                warn(format!("配方 {name} 的类型 {ty} 还不支持，跳过"));
                continue;
            }
        };
        match made {
            Ok((list, r)) => j[list].as_array_mut().expect("规则表没有配方表").push(r),
            Err(Fail::Cut) => {}
            Err(Fail::Bad(e)) => warn(format!("配方 {name}（{ty}）不加载：{e}")),
        }
    }
}

/// `ShapedRecipePattern`：各行一样宽，图案里的字符都在 `key` 里（空格是空格子）。
fn shaped(j: &Value, v: &Value) -> Result<(usize, Vec<String>, String, u64), Fail> {
    let rows: Vec<&str> = v["pattern"].as_array().ok_or("没有 pattern")?.iter().map(|r| r.as_str().ok_or("pattern 的一行不是字符串")).collect::<Result<_, _>>()?;
    let w = rows.first().map_or(0, |r| r.chars().count());
    if rows.is_empty() || w == 0 || rows.len() > 3 || w > 3 || rows.iter().any(|r| r.chars().count() != w) {
        return Err(format!("pattern {rows:?} 不合 3×3 以内、各行一样宽").into());
    }
    let key = v["key"].as_object().ok_or("没有 key")?;
    let mut cells = Vec::new();
    for c in rows.iter().flat_map(|r| r.chars()) {
        cells.push(match c {
            ' ' => String::new(),
            c => ingredient(j, key.get(&c.to_string()).ok_or_else(|| format!("pattern 里的 {c} 不在 key 里"))?)?,
        });
    }
    let (out, n) = result(&v["result"])?;
    Ok((w, cells, out, n))
}

fn shapeless(j: &Value, v: &Value) -> Result<(Vec<String>, String, u64), Fail> {
    let l = v["ingredients"].as_array().ok_or("没有 ingredients")?;
    if l.is_empty() || l.len() > 9 {
        return Err(format!("材料 {} 个，要 1～9 个", l.len()).into());
    }
    let key = l.iter().map(|x| ingredient(j, x)).collect::<Result<Vec<_>, _>>()?;
    let (out, n) = result(&v["result"])?;
    Ok((key, out, n))
}

/// 方块战利品表 `<ns>:blocks/<路径>` 记在方块 `<ns>:<路径>` 的名字下（规则表按 [`world::blocks::Block::name`] 查）。
fn loot(j: &mut Value, jars: &modjar::Jars) {
    let r = reg();
    for f in jars.data_files("loot_table") {
        let Some(path) = f.path.strip_prefix("blocks/") else { continue };
        let table = format!("{}:{}", f.namespace, f.path);
        let Some(v) = parse(&f.bytes, &format!("战利品表 {table}"), &f.jar) else { continue };
        let id = format!("{}:{path}", f.namespace);
        let key = r.find(&id).map_or(id, |b| b.name.to_string());
        let pools = match table_pools(j, &v) {
            Ok(p) => p,
            Err(e) => {
                warn(format!("战利品表 {table} 用了不支持的写法 {e}，这张表不掉东西"));
                Vec::new()
            }
        };
        j["loot"].as_object_mut().expect("规则表没有掉落表").insert(key, Value::Array(pools));
    }
}

/// 26.3 `LootTable`：`pools` 每个转成内部的 `{"e": [...], "if": ..., "n": ...}`。不支持的写法返回 Err（那个写法）。
fn table_pools(j: &Value, v: &Value) -> Result<Vec<Value>, String> {
    let m = v.as_object().ok_or("（表不是对象）")?;
    for (k, x) in m {
        match k.as_str() {
            "type" | "pools" | "random_sequence" => {}
            "functions" if x.as_array().is_some_and(|l| l.is_empty()) => {}
            k => return Err(format!("（表的 {k}）")),
        }
    }
    let mut out = Vec::new();
    for p in m.get("pools").and_then(Value::as_array).into_iter().flatten() {
        let p = p.as_object().ok_or("（池不是对象）")?;
        let mut pool = Map::new();
        for (k, x) in p {
            match k.as_str() {
                "rolls" => pool.insert("n".into(), json!(count(x)?)),
                // 挖方块时幸运是 0，bonus_rolls 不起作用
                "bonus_rolls" => None,
                "entries" => {
                    let l = x.as_array().ok_or("（entries 不是列表）")?;
                    // 一个池里多条要按权重抽一条，内部写法没有，先只认一条
                    let [e] = l.as_slice() else { return Err(format!("（一个池里 {} 条条目）", l.len())) };
                    pool.insert("e".into(), json!([entry(j, e)?]))
                }
                "conditions" => pool.insert("if".into(), conditions(j, x)?),
                "functions" if x.as_array().is_some_and(|l| l.is_empty()) => None,
                k => return Err(format!("（池的 {k}）")),
            };
        }
        out.push(Value::Object(pool));
    }
    Ok(out)
}

/// `rolls`：常数（26.3 `ConstantValue` 可以写成数字）；其他数值提供器不支持。
fn count(v: &Value) -> Result<i64, String> {
    match v.as_f64() {
        Some(n) => Ok(n.floor() as i64),
        None => Err(format!("rolls {v}")),
    }
}

fn entry(j: &Value, e: &Value) -> Result<Value, String> {
    let ty = e["type"].as_str().unwrap_or("");
    if ty != "minecraft:item" {
        return Err(ty.to_string());
    }
    let mut out = Map::new();
    for (k, x) in e.as_object().into_iter().flatten() {
        match k.as_str() {
            "type" => {}
            "name" => {
                let n = x.as_str().ok_or("（条目的 name 不是字符串）")?;
                reg().item(n).ok_or_else(|| format!("（物品 {n} 不存在）"))?;
                out.insert("item".into(), Value::String(n.to_string()));
            }
            "conditions" => {
                out.insert("if".into(), conditions(j, x)?);
            }
            // 只有一条时权重、品质不起作用
            "weight" | "quality" => {}
            "functions" if x.as_array().is_some_and(|l| l.is_empty()) => {}
            k => return Err(format!("（条目的 {k}）")),
        }
    }
    Ok(Value::Object(out))
}

/// 条件列表（都要满足）。
fn conditions(j: &Value, v: &Value) -> Result<Value, String> {
    let l = v.as_array().ok_or("（conditions 不是列表）")?;
    Ok(json!({ "all": l.iter().map(|c| condition(j, c)).collect::<Result<Vec<_>, _>>()? }))
}

fn condition(j: &Value, c: &Value) -> Result<Value, String> {
    let ty = c["condition"].as_str().unwrap_or("");
    if ty != "minecraft:match_tool" {
        return Err(ty.to_string());
    }
    let Some(p) = c.get("predicate") else { return Ok(Value::Bool(true)) };
    let p = p.as_object().ok_or("（match_tool 的谓词不是对象）")?;
    let mut all = Vec::new();
    for (k, x) in p {
        match k.as_str() {
            "items" => all.push(items(j, x)?),
            "count" | "components" | "predicates" => return Err(format!("（match_tool 谓词的 {k}）")),
            // ItemPredicate 的 codec 不认识的键忽略（窗户马赛克玻璃的 enchantments 就是这样）
            _ => {}
        }
    }
    Ok(json!({ "all": all }))
}

/// `items`：id、`#标签` 或 id 的列表；工具是其中之一。内部条件写成工具短名的 `any`。
fn items(j: &Value, v: &Value) -> Result<Value, String> {
    let r = reg();
    let one = |s: &str| -> Result<Vec<Value>, String> {
        let ids: Vec<world::BlockId> = match s.strip_prefix('#') {
            Some(t) => j["tags"].get(short(t)).and_then(Value::as_array).ok_or_else(|| format!("（match_tool 的物品标签 {s} 不存在）"))?.iter().filter_map(|x| r.item(x.as_str()?)).collect(),
            None => r.item(s).into_iter().collect(),
        };
        Ok(ids.into_iter().filter_map(|i| r.item_of(i)).map(|i| Value::String(i.name.to_string())).collect())
    };
    let names = match v {
        Value::String(s) => one(s)?,
        Value::Array(l) => l.iter().map(|x| x.as_str().ok_or("（items 写法）").map_err(String::from).and_then(one)).collect::<Result<Vec<_>, _>>()?.concat(),
        _ => return Err("（items 写法）".into()),
    };
    Ok(json!({ "any": names }))
}
