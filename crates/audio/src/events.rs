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

impl SoundEvents {
    pub fn new() -> Self {
        Self::default()
    }

    /// 加一份命名空间 `ns` 的 `sounds.json`：事件名记成 `ns:事件名`；声音名没写命名空间的当 `minecraft`（26.3
    /// `ResourceLocation` 的默认）。同名事件后加的盖掉先加的。解析不了的写警告、跳过。
    pub fn add_json(&mut self, ns: &str, bytes: &[u8]) {
        let _ = (ns, bytes);
        todo!("任务 11.6")
    }

    /// 加上每个模组 jar 的 `assets/<modId>/sounds.json`。
    pub fn add_mod_jars(&mut self, jars: &modjar::Jars) {
        let _ = jars;
        todo!("任务 11.6")
    }

    /// 事件 `event` 的声音；没写命名空间的当 `minecraft`。
    pub fn get(&self, event: &str) -> Option<&[SoundEntry]> {
        let _ = event;
        todo!("任务 11.6")
    }
}

/// 声音名对应的文件：(命名空间, jar 里的路径 `assets/<ns>/sounds/<路径>.ogg`)。没写命名空间的当 `minecraft`。
pub fn sound_file(name: &str) -> (String, String) {
    let _ = name;
    todo!("任务 11.6")
}

/// 从模组 jar 读声音 `name` 的 ogg 文件；命名空间是 `minecraft`、或者没有那个 jar、那个文件时是 None。
pub fn read_mod_sound(jars: &modjar::Jars, name: &str) -> Option<Vec<u8>> {
    let _ = (jars, name);
    todo!("任务 11.6")
}
