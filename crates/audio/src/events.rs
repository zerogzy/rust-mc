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
    /// `ResourceLocation` 的默认）。同名事件照 26.3 `SoundManager.Preparations.handleRegistration`：`replace` 为真时换掉
    /// 先加的声音，否则接在后面。解析不了的写警告、跳过。
    pub fn add_json(&mut self, ns: &str, bytes: &[u8]) {
        let v: serde_json::Value = match serde_json::from_slice(modjar::strip_bom(bytes)) {
            Ok(v) => v,
            Err(e) => {
                world::log::warn(format!("{ns} 的 sounds.json 读不出来：{e}"));
                return;
            }
        };
        for (k, ev) in v.as_object().into_iter().flatten() {
            let mut add = Vec::new();
            for s in ev["sounds"].as_array().into_iter().flatten() {
                let e = match s {
                    serde_json::Value::String(n) => SoundEntry { name: full(n), volume: 1.0, pitch: 1.0, weight: 1, attenuation: 16.0, is_event: false },
                    serde_json::Value::Object(m) => SoundEntry {
                        name: full(m.get("name").and_then(|n| n.as_str()).unwrap_or("")),
                        volume: m.get("volume").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                        pitch: m.get("pitch").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
                        weight: m.get("weight").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
                        attenuation: m.get("attenuation_distance").and_then(|x| x.as_f64()).unwrap_or(16.0) as f32,
                        is_event: m.get("type").and_then(|t| t.as_str()) == Some("event"),
                    },
                    _ => continue,
                };
                add.push(e);
            }
            let list = self.map.entry(format!("{ns}:{k}")).or_default();
            if ev["replace"].as_bool() == Some(true) {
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
