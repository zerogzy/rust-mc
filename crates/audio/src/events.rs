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
    /// "Invalid sounds.json" 跳过这个文件），写一条含事件名和原因的警告，这个文件一条都不加。
    pub fn add_json(&mut self, ns: &str, bytes: &[u8]) {
        let v: serde_json::Value = match serde_json::from_slice(modjar::strip_bom(bytes)) {
            Ok(v) => v,
            Err(e) => {
                world::log::warn(format!("{ns} 的 sounds.json 读不出来：{e}"));
                return;
            }
        };
        let Some(obj) = v.as_object() else {
            world::log::warn(format!("{ns} 的 sounds.json 不是对象，不读"));
            return;
        };
        let mut parsed = Vec::new();
        for (k, ev) in obj {
            match parse_event(ev) {
                Ok(p) => parsed.push((k, p)),
                Err(e) => {
                    world::log::warn(format!("{ns} 的 sounds.json 不合法（事件 {ns}:{k}：{e}），整个文件不读"));
                    return;
                }
            }
        }
        for (k, (replace, add)) in parsed {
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
    let replace = match ev.get("replace") {
        None => false,
        Some(r) => r.as_bool().ok_or("replace 不是布尔")?,
    };
    let num = |m: &serde_json::Map<String, Value>, k: &str, d: f64| -> Result<f64, String> {
        match m.get(k) {
            None => Ok(d),
            Some(x) => x.as_f64().ok_or_else(|| format!("{k} 不是数")),
        }
    };
    let mut out = Vec::new();
    for s in ev.get("sounds").and_then(Value::as_array).into_iter().flatten() {
        let e = match s {
            Value::String(n) => SoundEntry { name: sound_id(n)?, volume: 1.0, pitch: 1.0, weight: 1, attenuation: 16.0, is_event: false },
            Value::Object(m) => {
                let name = sound_id(m.get("name").ok_or("声音缺 name")?.as_str().ok_or("name 不是字符串")?)?;
                let volume = num(m, "volume", 1.0)? as f32;
                let pitch = num(m, "pitch", 1.0)? as f32;
                // GsonHelper.getAsInt：数字按 Java 的 (int) 截断
                let weight = num(m, "weight", 1.0)? as i32;
                if !(volume > 0.0) {
                    return Err(format!("{name} 的 volume 不大于 0"));
                }
                if !(pitch > 0.0) {
                    return Err(format!("{name} 的 pitch 不大于 0"));
                }
                if weight <= 0 {
                    return Err(format!("{name} 的 weight 不大于 0"));
                }
                let is_event = match m.get("type").map(|t| t.as_str()) {
                    None | Some(Some("file")) => false,
                    Some(Some("event")) => true,
                    Some(_) => return Err(format!("{name} 的 type 不认识")),
                };
                let attenuation = num(m, "attenuation_distance", 16.0)? as i32 as f32;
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
}
