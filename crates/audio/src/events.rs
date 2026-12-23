//! 声音事件表（原版 `SoundManager` 读 `sounds.json` 的做法）：事件 → 若干个声音；声音名是 `命名空间:路径`，文件在
//! `assets/<命名空间>/sounds/<路径>.ogg`（openspec 变更 mod-registry，design.md D9）。
//!
//! 原版和老模块的 `sounds.json` 由 client 交进来（资源索引、叠加包）；模组的从模组 jar 读（[`SoundEvents::add_mod_jars`]）。

use std::collections::HashMap;

/// 事件里的一个声音。
#[derive(Clone, Debug, PartialEq)]
pub struct SoundEntry {
    /// 声音名（`is_event` 时是别的事件的 id），带命名空间。
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    /// `attenuation_distance`，默认 16。
    pub attenuation: f32,
    /// `type` 是 `event`：引用别的事件。
    pub is_event: bool,
}

/// 事件 id（`命名空间:事件名`）→ 声音。
#[derive(Default)]
pub struct SoundEvents {
    map: HashMap<String, Vec<SoundEntry>>,
}

fn full(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

impl SoundEvents {
    pub fn new() -> Self {
        Self::default()
    }

    /// 加一份命名空间 `ns` 的 `sounds.json`：事件名记成 `ns:事件名`；声音名没写命名空间的当 `minecraft`（26.3
    /// `Identifier.parse` 的默认）。同名事件照 26.3 `SoundManager.Preparations.handleRegistration`：`replace` 为真时换掉
    /// 先加的声音，否则接在后面。照 26.3 `SoundEventRegistrationSerializer`：声音缺 `name`、名字不合法、`volume` /
    /// `pitch` / `weight` 不大于 0、`type` 不认识时整个文件解析失败（26.3 先解析整个文件再登记，失败写
    /// "Invalid sounds.json" 跳过这个文件），写一条含事件名和原因的警告，这个文件一条都不加；事件名重复的也是（Gson
    /// `MapTypeAdapterFactory` 报 duplicate key）。登记时按文件里的顺序，事件名不合法、事件的值是 `null`（`handleRegistration`
    /// 空指针）时前面的已经登记、它和后面的不登记。
    pub fn add_json(&mut self, ns: &str, bytes: &[u8]) {
        // 按文件里的顺序（Gson 的 LinkedTreeMap）：事件名不合法时前面的已经登记、后面的不登记
        let obj: Ordered = match serde_json::from_slice(modjar::strip_bom(bytes)) {
            Ok(v) => v,
            Err(e) => {
                world::log::warn(format!("{ns} 的 sounds.json 读不出来（或者不是对象）：{e}"));
                return;
            }
        };
        let mut parsed = Vec::new();
        for (i, (k, ev)) in obj.0.iter().enumerate() {
            if obj.0[..i].iter().any(|(o, _)| o == k) {
                world::log::warn(format!("{ns} 的 sounds.json 不合法（事件 {ns}:{k} 写了两次），整个文件不读"));
                return;
            }
            if ev.is_null() {
                parsed.push((k, None));
                continue;
            }
            match parse_event(ev) {
                Ok(p) => parsed.push((k, Some(p))),
                Err(e) => {
                    world::log::warn(format!("{ns} 的 sounds.json 不合法（事件 {ns}:{k}：{e}），整个文件不读"));
                    return;
                }
            }
        }
        for (k, p) in parsed {
            // SoundManager.prepare：Identifier.fromNamespaceAndPath 抛异常，这个文件余下的事件不登记
            if !world::id::valid_path(k) {
                world::log::warn(format!("{ns} 的 sounds.json 里事件名“{k}”不合法，它和后面的事件不读"));
                return;
            }
            // 值是 null：Gson 给 null 的登记，handleRegistration 空指针，同样被 prepare 的 catch 接住
            let Some((replace, add)) = p else {
                world::log::warn(format!("{ns} 的 sounds.json 里事件 {ns}:{k} 是 null，它和后面的事件不读"));
                return;
            };
            let list = self.map.entry(format!("{ns}:{k}")).or_default();
            if replace {
                list.clear();
            }
            list.extend(add);
        }
    }

    /// 加上每个模组 jar 的 `assets/<modId>/sounds.json`。
    pub fn add_mod_jars(&mut self, jars: &modjar::Jars) {
        for j in &jars.jars {
            if let Some(b) = j.read(&format!("assets/{}/sounds.json", j.mod_id)) {
                self.add_json(&j.mod_id, &b);
            }
        }
    }

    /// 事件 `event` 的声音；没写命名空间的当 `minecraft`。
    pub fn get(&self, event: &str) -> Option<&[SoundEntry]> {
        self.map.get(&full(event)).map(|v| v.as_slice())
    }

    /// 全部事件：(事件 id, 声音)。
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[SoundEntry])> {
        self.map.iter().map(|(k, v)| (k.as_str(), v.as_slice()))
    }
}

/// 保持键的顺序读一个 json 对象。
struct Ordered(Vec<(String, serde_json::Value)>);

impl<'de> serde::Deserialize<'de> for Ordered {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = Ordered;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("对象")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Ordered, A::Error> {
                let mut out = Vec::new();
                while let Some(kv) = m.next_entry()? {
                    out.push(kv);
                }
                Ok(Ordered(out))
            }
        }
        d.deserialize_map(V)
    }
}

/// Gson `JsonPrimitive.getAsString`：数、布尔也行，别的报错。
fn gson_string(v: &serde_json::Value, k: &str) -> Result<String, String> {
    match v {
        serde_json::Value::String(s) => Ok(s.clone()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::Bool(b) => Ok(b.to_string()),
        _ => Err(format!("{k} 不是字符串")),
    }
}

/// `GsonHelper.convertToBoolean`：布尔照用，字符串按 `Boolean.parseBoolean`（不分大小写的 "true"），数是假，别的报错。
fn gson_bool(v: &serde_json::Value, k: &str) -> Result<bool, String> {
    match v {
        serde_json::Value::Bool(b) => Ok(*b),
        serde_json::Value::String(s) => Ok(s.eq_ignore_ascii_case("true")),
        serde_json::Value::Number(_) => Ok(false),
        _ => Err(format!("{k} 不是布尔")),
    }
}

/// Java `Number.intValue`（Gson 的数字是 `LazilyParsedNumber`）：整数取低 32 位，小数去掉小数部分；不是数时 None。和
/// `assets` 里的同名函数一样。
fn java_int(v: &serde_json::Value) -> Option<i32> {
    v.as_i64().map(|n| n as i32).or_else(|| v.as_u64().map(|n| n as i32)).or_else(|| v.as_f64().map(|f| f as i64 as i32))
}

/// 照 `Identifier.parse` 补全命名空间并检查字符；不合法时报错。
fn sound_id(s: &str) -> Result<String, String> {
    let (ns, path) = match s.find(':') {
        Some(0) => ("minecraft", &s[1..]),
        Some(i) => (&s[..i], &s[i + 1..]),
        None => ("minecraft", s),
    };
    if world::id::valid_namespace(ns) && world::id::valid_path(path) { Ok(format!("{ns}:{path}")) } else { Err(format!("名字“{s}”不合法")) }
}

/// 一个事件（26.3 `SoundEventRegistration`）：(`replace`, 声音)。
fn parse_event(ev: &serde_json::Value) -> Result<(bool, Vec<SoundEntry>), String> {
    use serde_json::Value;
    let ev = ev.as_object().ok_or("不是对象")?;
    let replace = ev.get("replace").map_or(Ok(false), |r| gson_bool(r, "replace"))?;
    if let Some(s) = ev.get("subtitle") {
        gson_string(s, "subtitle")?;
    }
    let num = |m: &serde_json::Map<String, Value>, k: &str, d: f64| -> Result<f64, String> {
        match m.get(k) {
            None => Ok(d),
            Some(x) => x.as_f64().ok_or_else(|| format!("{k} 不是数")),
        }
    };
    let int = |m: &serde_json::Map<String, Value>, k: &str, d: i32| -> Result<i32, String> {
        match m.get(k) {
            None => Ok(d),
            Some(x) => java_int(x).ok_or_else(|| format!("{k} 不是数")),
        }
    };
    let mut out = Vec::new();
    let sounds = match ev.get("sounds") {
        None => &[][..],
        Some(Value::Array(a)) => a.as_slice(),
        Some(_) => return Err("sounds 不是数组".into()),
    };
    for s in sounds {
        let e = match s {
            Value::String(n) => SoundEntry { name: sound_id(n)?, volume: 1.0, pitch: 1.0, weight: 1, attenuation: 16.0, is_event: false },
            Value::Object(m) => {
                let name = sound_id(&gson_string(m.get("name").ok_or("声音缺 name")?, "name")?)?;
                let volume = num(m, "volume", 1.0)? as f32;
                let pitch = num(m, "pitch", 1.0)? as f32;
                // GsonHelper.getAsInt：Number.intValue（整数取低 32 位，小数去掉小数部分）
                let weight = int(m, "weight", 1)?;
                if !(volume > 0.0) {
                    return Err(format!("{name} 的 volume 不大于 0"));
                }
                if !(pitch > 0.0) {
                    return Err(format!("{name} 的 pitch 不大于 0"));
                }
                if weight <= 0 {
                    return Err(format!("{name} 的 weight 不大于 0"));
                }
                let is_event = match m.get("type").map(|t| gson_string(t, "type")).transpose()?.as_deref() {
                    None | Some("file") => false,
                    Some("event") => true,
                    Some(_) => return Err(format!("{name} 的 type 不认识")),
                };
                for k in ["preload", "stream"] {
                    if let Some(b) = m.get(k) {
                        gson_bool(b, k)?;
                    }
                }
                let attenuation = int(m, "attenuation_distance", 16)? as f32;
                SoundEntry { name, volume, pitch, weight: weight as u32, attenuation, is_event }
            }
            _ => return Err("声音不是字符串也不是对象".into()),
        };
        out.push(e);
    }
    Ok((replace, out))
}

/// 声音名对应的文件：(命名空间, jar 里的路径 `assets/<ns>/sounds/<路径>.ogg`)。没写命名空间的当 `minecraft`。
pub fn sound_file(name: &str) -> (String, String) {
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    (ns.to_string(), format!("assets/{ns}/sounds/{path}.ogg"))
}

/// 从模组 jar 读声音 `name` 的 ogg 文件；命名空间是 `minecraft`、或者没有那个 jar、那个文件时是 None。
pub fn read_mod_sound(jars: &modjar::Jars, name: &str) -> Option<Vec<u8>> {
    let (ns, path) = sound_file(name);
    jars.read(&ns, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 26.3 `SoundEventRegistrationSerializer` 解析失败的写法：整个文件不读，写一条含事件名的警告。
    #[test]
    fn bad_sounds_json_rejected_whole() {
        for bad in [
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"volume": 1}]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"name": "x", "volume": 0}]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"name": "x", "weight": 0}]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"name": "x", "pitch": -1}]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"name": "x", "type": "nope"}]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": ["Bad Name"]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": "x"}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": null}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"replace": [true]}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"subtitle": {}}}"#,
            r#"{"a": {"sounds": ["ok"]}, "b": {"sounds": [{"name": "x", "stream": []}]}}"#,
        ] {
            let log = world::log::Capture::start();
            let mut e = SoundEvents::new();
            e.add_json("rmc_test_a", bad.as_bytes());
            assert!(e.get("rmc_test_a:a").is_none(), "{bad}：整个文件都不该读");
            assert!(log.lines().iter().any(|l| l.contains("rmc_test_a:b")), "{bad}：{:#?}", log.lines());
        }
    }

    #[test]
    fn good_sounds_json() {
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"a": {"sounds": ["x", {"name": "rmc_test_a:y", "weight": 2.7, "type": "event", "attenuation_distance": 8}]}}"#);
        let a = e.get("rmc_test_a:a").unwrap();
        assert_eq!(a[0].name, "minecraft:x");
        assert_eq!((a[1].name.as_str(), a[1].weight, a[1].is_event, a[1].attenuation), ("rmc_test_a:y", 2, true, 8.0));
    }

    /// Gson 的宽松写法：`replace` 是字符串 "TRUE" 为真、数为假；`name` 可以是数（统一审查第 2 轮 A16）。
    #[test]
    fn gson_primitives() {
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"a": {"sounds": ["one"]}, "b": {"sounds": ["two"]}}"#);
        e.add_json("rmc_test_a", br#"{"a": {"replace": "TRUE", "sounds": [{"name": 5, "preload": "yes"}]}, "b": {"replace": 1, "sounds": ["three"]}}"#);
        let names = |k: &str| e.get(k).unwrap().iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("rmc_test_a:a"), ["minecraft:5"]);
        assert_eq!(names("rmc_test_a:b"), ["minecraft:two", "minecraft:three"]);
    }

    /// 事件名不合法：文件里排在它前面的照样登记，它和后面的不登记（26.3 `SoundManager.prepare` 登记时抛异常）。
    #[test]
    fn bad_event_name_stops_the_rest() {
        let log = world::log::Capture::start();
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"z_first": {"sounds": ["x"]}, "Bad": {"sounds": ["x"]}, "a_last": {"sounds": ["x"]}}"#);
        assert!(e.get("rmc_test_a:z_first").is_some(), "排在前面的照样登记");
        assert!(e.get("rmc_test_a:a_last").is_none(), "排在后面的不登记");
        assert!(log.lines().iter().any(|l| l.contains("Bad")), "{:#?}", log.lines());
    }

    /// 坏数据照 26.3（统一审查第 3 轮 A22）：事件名重复的整个文件不读；事件的值是 null 时它和后面的不登记；weight、
    /// attenuation_distance 按 Java 的 intValue 取低 32 位（4294967296 → 0，weight 不大于 0，整个文件不读）。
    #[test]
    fn gson_edge_cases_like_26_3() {
        let log = world::log::Capture::start();
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"a": {"sounds": ["x"]}, "a": {"sounds": ["y"]}}"#);
        assert!(e.get("rmc_test_a:a").is_none(), "重复的事件名：整个文件不读");
        assert!(log.lines().iter().any(|l| l.contains("rmc_test_a:a") && l.contains("两次")), "{:#?}", log.lines());
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"z_first": {"sounds": ["x"]}, "b": null, "a_last": {"sounds": ["x"]}}"#);
        assert!(e.get("rmc_test_a:z_first").is_some(), "排在 null 前面的照样登记");
        assert!(e.get("rmc_test_a:a_last").is_none(), "排在 null 后面的不登记");
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"a": {"sounds": [{"name": "x", "weight": 4294967296}]}}"#);
        assert!(e.get("rmc_test_a:a").is_none(), "weight 取低 32 位是 0：整个文件不读");
        let mut e = SoundEvents::new();
        e.add_json("rmc_test_a", br#"{"a": {"sounds": [{"name": "x", "weight": 4294967298, "attenuation_distance": 4294967304}]}}"#);
        let s = &e.get("rmc_test_a:a").expect("应登记")[0];
        assert_eq!((s.weight, s.attenuation), (2, 8.0));
    }
}
