//! 标签文件的解析和展开，方块标签（`blocks::builder`）和物品标签（sim 的规则表）共用。
//!
//! - 解析照 26.3 `TagFile.CODEC`：`values` 必填、是列表；条目是字符串（`#` 开头是标签）或者 `{"id": 字符串, "required": 布尔}`；
//!   `id` 去掉 `#` 后要是合法的名字（`ExtraCodecs.TAG_OR_ELEMENT_ID`，没写命名空间的当 `minecraft`）；`replace` 可选、布尔。
//!   不合格时整个文件解析失败（26.3 `TagLoader.load` 写 "Couldn't read tag list" 跳过这一个文件，同名标签别处的条目照样建）。
//! - 展开照 26.3 `TagLoader.build`：引用的标签先建；`required: false` 的条目找不到就跳过；必需的条目找不到时整个标签不加载；
//!   成环的引用在环上断开一处，断开的那一条当作找不到，断在哪和原版一样（见 [`order`]）。

use crate::id::{MINECRAFT, valid_namespace, valid_path};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

/// 标签里的一个条目（26.3 `TagEntry`）：完整 id，或者 `#标签`（`tag` 为真，`id` 是标签的完整 id）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub tag: bool,
    pub required: bool,
}

impl std::fmt::Display for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}{}", if self.tag { "#" } else { "" }, self.id, if self.required { "" } else { "?" })
    }
}

/// 解析好的一个标签文件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub replace: bool,
    pub values: Vec<Entry>,
}

/// 照 `Identifier.parse` 补全命名空间（在第一个 `:` 断开，没有 `:` 或 `:` 在开头时是 `minecraft`）；不合法是 None。
fn full_id(s: &str) -> Option<String> {
    let (ns, path) = match s.find(':') {
        Some(0) => (MINECRAFT, &s[1..]),
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (MINECRAFT, s),
    };
    (valid_namespace(ns) && valid_path(path)).then(|| format!("{ns}:{path}"))
}

fn entry(e: &Value) -> Result<Entry, String> {
    let (s, required) = match e {
        Value::String(s) => (s.as_str(), true),
        Value::Object(m) => {
            let id = m.get("id").ok_or("条目缺 id")?.as_str().ok_or("条目的 id 不是字符串")?;
            let required = match m.get("required") {
                None => true,
                Some(r) => r.as_bool().ok_or("条目的 required 不是布尔")?,
            };
            (id, required)
        }
        _ => return Err(format!("条目 {e} 不是字符串也不是对象")),
    };
    let (tag, rest) = match s.strip_prefix('#') {
        Some(t) => (true, t),
        None => (false, s),
    };
    let id = full_id(rest).ok_or_else(|| format!("条目“{s}”不是合法的名字"))?;
    Ok(Entry { id, tag, required })
}

/// 原版 26.3 标签的原样写法（`data/vanilla_tags.json`，`tools/方块导出/vanilla_tags.py` 从原版 jar 导出）：`block`、`item` 两段，
/// 每段是 标签路径 → 标签文件。每次调用现解析一份、用完就丢（只在建注册表和规则表时各用一次，不常驻内存）。
pub fn vanilla() -> Value {
    serde_json::from_str(include_str!("../data/vanilla_tags.json")).expect("vanilla_tags.json 坏了")
}

/// 本项目砍掉了一些原版方块和物品（docs/总纲/内容取舍.md）：原版标签和模组 jar 的标签里指向 `minecraft:` 的直接条目都当作
/// 不必需的（26.3 里它们都在，标签照样加载）。
pub fn vanilla_optional(list: Vec<Entry>) -> Vec<Entry> {
    list.into_iter().map(|e| Entry { required: e.required && (e.tag || !e.id.starts_with("minecraft:")), ..e }).collect()
}

/// 解析一个标签文件（`json` 是整个文件）。不合格时返回原因，调用方写警告、跳过这个文件。
pub fn parse(json: &Value) -> Result<File, String> {
    let obj = json.as_object().ok_or("不是对象")?;
    let replace = match obj.get("replace") {
        None => false,
        Some(r) => r.as_bool().ok_or("replace 不是布尔")?,
    };
    let values = obj.get("values").ok_or("缺 values")?.as_array().ok_or("values 不是列表")?;
    let values = values.iter().map(entry).collect::<Result<Vec<_>, _>>()?;
    Ok(File { replace, values })
}

/// 展开全部标签（26.3 `TagLoader.build`）：`builders` 是每个标签合并好的条目，`resolve` 把元素的完整 id 换成成员（找不到是
/// None）。结果里每个标签是成员列表（按加进去的顺序、不重复），不加载的是 None；不加载的写一条含 `what`、标签名和缺的条目的
/// 警告。先后照 [`order`]，结果和 `builders` 的遍历顺序无关。
pub fn build<K: Copy + PartialEq>(builders: &HashMap<String, Vec<Entry>>, resolve: impl Fn(&str) -> Option<K>, what: &str) -> HashMap<String, Option<Vec<K>>> {
    let mut built: HashMap<String, Option<Vec<K>>> = HashMap::with_capacity(builders.len());
    for name in order(builders) {
        let mut out: Vec<K> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for e in &builders[name] {
            let one;
            let got = if e.tag {
                built.get(&e.id).and_then(|b| b.as_deref())
            } else {
                one = resolve(&e.id);
                one.as_ref().map(std::slice::from_ref)
            };
            match got {
                Some(v) => {
                    for &k in v {
                        if !out.contains(&k) {
                            out.push(k);
                        }
                    }
                }
                None if e.required => missing.push(e.to_string()),
                None => {}
            }
        }
        if !missing.is_empty() {
            crate::log::warn(format!("{what} {name} 不加载：缺了这些条目：{}", missing.join(", ")));
        }
        built.insert(name.to_string(), missing.is_empty().then_some(out));
    }
    built
}

/// 标签按什么先后建（`DependencySorter.orderByDependencies`）：先连必需的引用，再连不是必需的，会连成环的那一条不连；
/// 每个标签等它连上的都建完了再建。没连上的引用，建的时候那个标签还没有，就是找不到。
fn order(builders: &HashMap<String, Vec<Entry>>) -> Vec<&str> {
    let names = hash_order(builders);
    let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
    for required in [true, false] {
        for &name in &names {
            for e in builders[name].iter().filter(|e| e.tag && e.required == required && builders.contains_key(&e.id)) {
                if !reaches(&uses, &e.id, name) {
                    let list = uses.entry(name).or_default();
                    if !list.contains(&e.id.as_str()) {
                        list.push(&e.id);
                    }
                }
            }
        }
    }
    let (mut out, mut seen) = (Vec::with_capacity(names.len()), HashSet::new());
    // 第二项：它用到的都建完了
    let mut stack: Vec<(&str, bool)> = names.iter().rev().map(|&n| (n, false)).collect();
    while let Some((name, ready)) = stack.pop() {
        if ready {
            out.push(name);
        } else if seen.insert(name) {
            stack.push((name, true));
            stack.extend(uses.get(name).into_iter().flatten().map(|&u| (u, false)));
        }
    }
    out
}

/// 从 `from` 顺着引用走不走得到 `to`；就是同一个也算。
fn reaches<'a>(uses: &HashMap<&'a str, Vec<&'a str>>, from: &'a str, to: &str) -> bool {
    let (mut todo, mut seen) = (vec![from], HashSet::new());
    while let Some(n) = todo.pop() {
        if n == to {
            return true;
        }
        if seen.insert(n) {
            todo.extend(uses.get(n).into_iter().flatten());
        }
    }
    false
}

/// 原版遍历全部标签的先后，成了环断在哪一处由它定。原版把标签放在 Java 的 `HashMap` 里：按 `Identifier.hashCode` 分桶；
/// 同一个桶里后读的在前（`TagLoader.load` 用的 `computeIfAbsent` 从桶头插），读的先后是文件路径的先后（`Identifier.compareTo`）。
/// 一个桶里挤了 8 个以上、变成树的不管。
fn hash_order(builders: &HashMap<String, Vec<Entry>>) -> Vec<&str> {
    // 装到 3/4 以上就翻倍
    let mut cap = 16usize;
    while builders.len() > cap / 4 * 3 {
        cap *= 2;
    }
    // `String.hashCode`（名字都是 ASCII）
    let hash = |s: &str| s.bytes().fold(0i32, |h, b| h.wrapping_mul(31).wrapping_add(b as i32));
    let mut names: Vec<&str> = builders.keys().map(String::as_str).collect();
    names.sort_by_cached_key(|n| {
        let (space, path) = n.split_once(':').unwrap_or((MINECRAFT, n));
        let h = hash(space).wrapping_mul(31).wrapping_add(hash(path)) as u32;
        ((h ^ h >> 16) as usize & (cap - 1), Reverse((format!("{path}.json"), space)))
    });
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn e(id: &str, tag: bool, required: bool) -> Entry {
        Entry { id: id.to_string(), tag, required }
    }

    #[test]
    fn parse_entries() {
        let f = parse(&json!({"replace": true, "values": ["stone", "#rmc_test_a:t", {"id": ":dirt", "required": false}, {"id": "#walls"}]})).unwrap();
        assert!(f.replace);
        assert_eq!(f.values, vec![e("minecraft:stone", false, true), e("rmc_test_a:t", true, true), e("minecraft:dirt", false, false), e("minecraft:walls", true, true)]);
        assert_eq!(parse(&json!({"values": []})).unwrap(), File { replace: false, values: vec![] });
    }

    /// 26.3 `TagFile.CODEC` 解析失败的写法：整个文件不要。
    #[test]
    fn bad_files_rejected() {
        for bad in [
            json!({}),
            json!([]),
            json!({"values": "stone"}),
            json!({"values": ["Bad Id"]}),
            json!({"values": [1]}),
            json!({"values": [{"required": true}]}),
            json!({"values": [{"id": 3}]}),
            json!({"values": [{"id": "stone", "required": "no"}]}),
            json!({"replace": "yes", "values": []}),
            json!({"values": ["#bad tag"]}),
        ] {
            assert!(parse(&bad).is_err(), "{bad} 应解析失败");
        }
    }

    #[test]
    fn build_by_dependency() {
        let mut b = HashMap::new();
        // a 引用后定义的 b；c 缺必需条目整个不加载；d 引用 c 也不加载；e 引用 c 但不必需
        b.insert("t:a".to_string(), vec![e("t:x", false, true), e("t:b", true, true)]);
        b.insert("t:b".to_string(), vec![e("t:y", false, true), e("t:x", false, true)]);
        b.insert("t:c".to_string(), vec![e("t:x", false, true), e("t:nope", false, true)]);
        b.insert("t:d".to_string(), vec![e("t:c", true, true)]);
        b.insert("t:e".to_string(), vec![e("t:c", true, false), e("t:nope", false, false), e("t:y", false, true)]);
        b.insert("t:loop".to_string(), vec![e("t:loop", true, true)]);
        let ids = ["t:x", "t:y"];
        let r = build(&b, |s| ids.iter().position(|&i| i == s), "标签");
        assert_eq!(r["t:a"], Some(vec![0, 1]));
        assert_eq!(r["t:b"], Some(vec![1, 0]));
        assert_eq!(r["t:c"], None);
        assert_eq!(r["t:d"], None);
        assert_eq!(r["t:e"], Some(vec![1]));
        assert_eq!(r["t:loop"], None);
    }

    /// 互相引用、成环的标签最后各有什么，和原版 `TagLoader` 算出来的一样（`tools/命令导出/标签.sh` 导出）。
    #[test]
    fn cycles_break_like_vanilla() {
        let (mut cases, mut cut) = (0, 0);
        for (n, line) in include_str!("../tests/data/tag_order.jsonl").lines().enumerate() {
            let v: Value = serde_json::from_str(line).unwrap();
            let builders: HashMap<String, Vec<Entry>> =
                v["tags"].as_object().unwrap().iter().map(|(k, list)| (k.clone(), parse(&json!({ "values": list })).unwrap().values)).collect();
            // 成员就用编号
            let ids: Vec<&str> = builders.values().flatten().filter(|e| !e.tag).map(|e| e.id.as_str()).collect();
            let built = build(&builders, |s| ids.iter().position(|&i| i == s), "标签");
            for (name, got) in &built {
                let got = got.as_ref().map(|l| l.iter().map(|&i| ids[i]).collect::<Vec<_>>());
                let want = v["built"].get(name).map(|l| l.as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect::<Vec<_>>());
                assert_eq!(got, want, "第 {} 组的 {name}", n + 1);
                cut += builders[name].iter().filter(|e| e.tag && !e.required && built[&e.id].is_some() && !got.iter().flatten().any(|m| *m == format!("e:{}", e.id.replace(':', "/")))).count();
            }
            cases += 1;
        }
        assert!(cases == 52 && cut > 50, "前提：{cases} 组，断开了 {cut} 处");
    }
}
