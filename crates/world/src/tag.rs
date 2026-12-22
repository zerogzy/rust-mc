//! 标签文件的解析和展开，方块标签（`blocks::builder`）和物品标签（sim 的规则表）共用。
//!
//! - 解析照 26.3 `TagFile.CODEC`：`values` 必填、是列表；条目是字符串（`#` 开头是标签）或者 `{"id": 字符串, "required": 布尔}`；
//!   `id` 去掉 `#` 后要是合法的名字（`ExtraCodecs.TAG_OR_ELEMENT_ID`，没写命名空间的当 `minecraft`）；`replace` 可选、布尔。
//!   不合格时整个文件解析失败（26.3 `TagLoader.load` 写 "Couldn't read tag list" 跳过这一个文件，同名标签别处的条目照样建）。
//! - 展开照 26.3 `TagLoader.build`：引用的标签先建；`required: false` 的条目找不到就跳过；必需的条目找不到时整个标签不加载；
//!   成环的引用当作找不到。

use crate::id::{MINECRAFT, valid_namespace, valid_path};
use serde_json::Value;
use std::collections::HashMap;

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

/// 解析一个标签文件（`json` 是整个文件）。不合格时返回原因，调用方写警告、跳过这个文件。
/// 原版 26.3 标签的原样写法（`data/vanilla_tags.json`，`tools/方块导出/vanilla_tags.py` 从原版 jar 导出）：`block`、`item` 两段，
/// 每段是 标签路径 → 标签文件。
pub fn vanilla() -> &'static Value {
    static V: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    V.get_or_init(|| serde_json::from_str(include_str!("../data/vanilla_tags.json")).expect("vanilla_tags.json 坏了"))
}

/// 本项目砍掉了一些原版方块和物品（docs/总纲/内容取舍.md）：原版标签和模组 jar 的标签里指向 `minecraft:` 的直接条目都当作
/// 不必需的（26.3 里它们都在，标签照样加载）。
pub fn vanilla_optional(list: Vec<Entry>) -> Vec<Entry> {
    list.into_iter().map(|e| Entry { required: e.required && (e.tag || !e.id.starts_with("minecraft:")), ..e }).collect()
}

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
/// 警告。按标签名的顺序展开，结果和 `HashMap` 的遍历顺序无关。
pub fn build<K: Copy + PartialEq>(builders: &HashMap<String, Vec<Entry>>, resolve: impl Fn(&str) -> Option<K>, what: &str) -> HashMap<String, Option<Vec<K>>> {
    let mut built = HashMap::new();
    let mut names: Vec<&String> = builders.keys().collect();
    names.sort();
    for n in names {
        expand(n, builders, &resolve, what, &mut built, &mut Vec::new());
    }
    built
}

fn expand<K: Copy + PartialEq>(
    name: &str,
    builders: &HashMap<String, Vec<Entry>>,
    resolve: &impl Fn(&str) -> Option<K>,
    what: &str,
    built: &mut HashMap<String, Option<Vec<K>>>,
    stack: &mut Vec<String>,
) -> Option<Vec<K>> {
    if let Some(b) = built.get(name) {
        return b.clone();
    }
    if stack.iter().any(|s| s == name) {
        return None;
    }
    let list = builders.get(name)?;
    stack.push(name.to_string());
    let mut out: Vec<K> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for e in list {
        let got = if e.tag {
            if builders.contains_key(&e.id) { expand(&e.id, builders, resolve, what, built, stack) } else { None }
        } else {
            resolve(&e.id).map(|k| vec![k])
        };
        match got {
            Some(v) => {
                for k in v {
                    if !out.contains(&k) {
                        out.push(k);
                    }
                }
            }
            None if e.required => missing.push(e.to_string()),
            None => {}
        }
    }
    stack.pop();
    let res = if missing.is_empty() {
        Some(out)
    } else {
        crate::log::warn(format!("{what} {name} 不加载：缺了这些条目：{}", missing.join(", ")));
        None
    };
    built.insert(name.to_string(), res.clone());
    res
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
}
