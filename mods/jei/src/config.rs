//! 开关和书签，存在配置目录的 `jei.json`。

use modapi::{reg, warn};
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "jei.json";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub show: bool,
    pub cheat: bool,
    pub marks: bool,
    pub history: bool,
    /// 书签配方优先、能做的优先。
    pub first: [bool; 2],
    /// 书签：物品的完整名字，或者“类/配方”。
    pub list: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { show: true, cheat: false, marks: true, history: false, first: [true; 2], list: Vec::new() }
    }
}

/// 物品的完整名字。
pub fn full_name(id: modapi::BlockId) -> String {
    reg().item_ident(id).map_or_else(String::new, |i| i.as_str().to_owned())
}

impl Config {
    /// 没有文件是默认的；读不懂的改名留着，用默认的。
    pub fn load(dir: &Path) -> Self {
        let f = dir.join(FILE);
        let Ok(b) = std::fs::read(&f) else { return Self::default() };
        Self::parse(&b).unwrap_or_else(|e| {
            warn(format!("JEI 的设置 {FILE} 读不懂（{e}），用默认的，原文件改名为 {FILE}.damaged"));
            let _ = std::fs::rename(&f, f.with_extension("json.damaged"));
            Self::default()
        })
    }

    /// 书签里的物品写完整名字：旧名字按别名找到；“类/配方”的不动，认不得的原样留着（读书签时跳过）。
    pub fn parse(b: &[u8]) -> Result<Self, serde_json::Error> {
        let mut c: Self = serde_json::from_slice(b)?;
        for n in c.list.iter_mut().filter(|n| !n.contains('/')) {
            if let Some(id) = reg().item(n) {
                *n = full_name(id);
            }
        }
        Ok(c)
    }

    pub fn save(&self, dir: &Path) {
        let r = serde_json::to_vec_pretty(self).map_err(std::io::Error::other).and_then(|b| std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(FILE), b)));
        if let Err(e) = r {
            warn(format!("JEI 的设置没存上：{e}"));
        }
    }
}
