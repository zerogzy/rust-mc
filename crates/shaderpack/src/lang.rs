//! 语言文件。照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/LanguageMap.java。

use crate::{Source, props};
use std::collections::BTreeMap;

/// 语言代码（小写）→ 键 → 文字。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Languages(pub BTreeMap<String, BTreeMap<String, String>>);

impl Languages {
    pub fn load(source: &Source) -> Languages {
        let mut out = Languages::default();
        for p in source.paths() {
            let Some(name) = p.strip_prefix("lang/").map(|n| n.to_lowercase()) else { continue };
            let Some(code) = name.strip_suffix(".lang") else { continue };
            if let Some(text) = source.text(p) {
                out.0.insert(code.into(), props::parse(&text).into_iter().collect());
            }
        }
        out
    }

    /// 当前语言没有的退回 `en_us`。键例如 `option.A`、`option.A.comment`、`value.A.1`、`screen.SUB`、`profile.LOW`。
    pub fn get(&self, lang: &str, key: &str) -> Option<&str> {
        [lang.to_lowercase().as_str(), "en_us"].iter().find_map(|l| self.0.get(*l)?.get(key)).map(|s| s.as_str())
    }
}
