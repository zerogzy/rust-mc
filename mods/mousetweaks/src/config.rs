//! 配置 `MouseTweaks.cfg`（openspec 变更 mod-config-commands，design.md D4）。
//!
//! 照抄 Mouse Tweaks 2.31 `yalter/mousetweaks/Config`（`read`、`save`、`parseIntOrDefault`）、`Constants`、`WheelSearchOrder`、
//! `WheelScrollDirection`、`ScrollItemScaling` 的字节码：Java `Properties` 格式，没有文件时按固定的先后写 8 行默认值，
//! 读的时候已有的文件不改写，读不懂的数字用默认值；关掉设置界面时存（[`crate::screen`]）。
//! 改动：`Debug` 只存不用（原件用它开调试日志）；原件每次打开容器界面重读一次文件，这里在启动时和打开设置界面时读。

use std::path::Path;

/// `Config` 的字段。
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Config {
    pub rmb_tweak: bool,
    pub lmb_tweak_with_item: bool,
    pub lmb_tweak_without_item: bool,
    pub wheel_tweak: bool,
    pub wheel_search_order: WheelSearchOrder,
    pub wheel_scroll_direction: WheelScrollDirection,
    pub scroll_item_scaling: ScrollItemScaling,
    /// 只存不用（原件用它开调试日志）。
    pub debug: bool,
}

/// `Config.save` 写出的先后和默认值。
const DEFAULTS: [(&str, i32); 8] = [
    ("RMBTweak", 1),
    ("LMBTweakWithItem", 1),
    ("LMBTweakWithoutItem", 1),
    ("WheelTweak", 1),
    ("WheelSearchOrder", 1),
    ("WheelScrollDirection", 0),
    ("ScrollItemScaling", 0),
    ("Debug", 0),
];

impl Default for Config {
    fn default() -> Self {
        Self::parse("")
    }
}

impl Config {
    /// `Config.read`：没有文件就写一份默认的；别的读写错误写警告，用默认值。
    pub fn load(dir: &Path) -> Self {
        let path = dir.join("MouseTweaks.cfg");
        match std::fs::read(&path) {
            // Properties.load(Reader) 按平台编码读；键和值都是 ASCII，别的字节认不出不碍事
            Ok(b) => Self::parse(&String::from_utf8_lossy(&b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let c = Self::default();
                c.save(dir);
                c
            }
            Err(e) => {
                modapi::warn(format!("Failed to read the config file: {}：{e}", path.display()));
                Self::default()
            }
        }
    }

    /// `Config.save`：按固定的先后写 8 行；写不了写警告。
    pub fn save(&self, dir: &Path) {
        let path = dir.join("MouseTweaks.cfg");
        let values = [
            self.rmb_tweak as i32,
            self.lmb_tweak_with_item as i32,
            self.lmb_tweak_without_item as i32,
            self.wheel_tweak as i32,
            self.wheel_search_order as i32,
            self.wheel_scroll_direction as i32,
            self.scroll_item_scaling as i32,
            self.debug as i32,
        ];
        let text: String = DEFAULTS.iter().zip(values).map(|((k, _), v)| format!("{k}={v}\n")).collect();
        if let Err(e) = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, text)) {
            modapi::warn(format!("Failed to write the config file: {}：{e}", path.display()));
        }
    }

    fn parse(text: &str) -> Self {
        let p = properties(text);
        let int = |key: &str| {
            let default = DEFAULTS.iter().find(|d| d.0 == key).expect("都在 DEFAULTS 里").1;
            // 后写的盖掉先写的；Integer.parseInt 不去空白，认前面的 + 和 -
            p.iter().rev().find(|(k, _)| k == key).and_then(|(_, v)| v.parse().ok()).unwrap_or(default)
        };
        Self {
            rmb_tweak: int("RMBTweak") != 0,
            lmb_tweak_with_item: int("LMBTweakWithItem") != 0,
            lmb_tweak_without_item: int("LMBTweakWithoutItem") != 0,
            wheel_tweak: int("WheelTweak") != 0,
            wheel_search_order: WheelSearchOrder::from_id(int("WheelSearchOrder")),
            wheel_scroll_direction: WheelScrollDirection::from_id(int("WheelScrollDirection")),
            scroll_item_scaling: ScrollItemScaling::from_id(int("ScrollItemScaling")),
            debug: int("Debug") != 0,
        }
    }
}

/// `java.util.Properties.load`：`#`、`!` 开头是注释；键到第一个没转义的 `=`、`:` 或空白为止；行尾的 `\` 接下一行。
/// `\uXXXX` 不认（这个文件里只有数字）。
fn properties(text: &str) -> Vec<(String, String)> {
    let blank = |c: char| matches!(c, ' ' | '\t' | '\x0c');
    let text = text.replace("\r\n", "\n");
    let mut out = Vec::new();
    let mut lines = text.split(['\n', '\r']).map(|l| l.trim_start_matches(blank));
    while let Some(first) = lines.next() {
        if first.is_empty() || first.starts_with(['#', '!']) {
            continue;
        }
        let mut line = first.to_string();
        // 行尾有奇数个反斜杠：接下一行
        while line.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1 {
            line.pop();
            match lines.next() {
                Some(l) => line.push_str(l),
                None => break,
            }
        }
        let mut chars = line.chars().peekable();
        let mut read = |stop: &dyn Fn(char) -> bool| {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if stop(c) {
                    break;
                }
                chars.next();
                match c {
                    '\\' => s.extend(chars.next().map(|c| match c {
                        't' => '\t',
                        'n' => '\n',
                        'r' => '\r',
                        'f' => '\x0c',
                        c => c,
                    })),
                    c => s.push(c),
                }
            }
            s
        };
        let key = read(&|c| blank(c) || c == '=' || c == ':');
        // 空白、最多一个分隔符、空白
        let rest = read(&|_| false);
        let rest = rest.trim_start_matches(blank);
        let value = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start_matches(blank);
        out.push((key, value.to_string()));
    }
    out
}

/// `WheelSearchOrder`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WheelSearchOrder {
    FirstToLast,
    LastToFirst,
}

impl WheelSearchOrder {
    pub(crate) fn from_id(id: i32) -> Self {
        if id == 0 { Self::FirstToLast } else { Self::LastToFirst }
    }
}

/// `WheelScrollDirection`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WheelScrollDirection {
    Normal,
    Inverted,
    InventoryPositionAware,
    InventoryPositionAwareInverted,
}

impl WheelScrollDirection {
    pub(crate) fn from_id(id: i32) -> Self {
        match id {
            0 => Self::Normal,
            1 => Self::Inverted,
            2 => Self::InventoryPositionAware,
            _ => Self::InventoryPositionAwareInverted,
        }
    }

    pub fn is_inverted(self) -> bool {
        matches!(self, Self::Inverted | Self::InventoryPositionAwareInverted)
    }

    pub fn is_position_aware(self) -> bool {
        matches!(self, Self::InventoryPositionAware | Self::InventoryPositionAwareInverted)
    }
}

/// `ScrollItemScaling`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScrollItemScaling {
    /// 滚多少算多少
    Proportional,
    /// 一次滚动只算一格
    AlwaysOne,
}

impl ScrollItemScaling {
    pub(crate) fn from_id(id: i32) -> Self {
        if id == 0 { Self::Proportional } else { Self::AlwaysOne }
    }

    pub fn scale(self, d: f64) -> f64 {
        match self {
            Self::Proportional => d,
            Self::AlwaysOne => java_signum(d),
        }
    }
}

/// `Math.signum`：0 还是 0（Rust 的 `f64::signum(0.0)` 是 1）。
pub fn java_signum(d: f64) -> f64 {
    if d == 0.0 || d.is_nan() { d } else { d.signum() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_like_java() {
        let p = properties("# 注释\r\n! 也是\n  a = 1\r\nb:2\nc 3\nd\\=e==4\nlong=1\\\n   2\n\nempty\n");
        let p: Vec<(&str, &str)> = p.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(p, [("a", "1"), ("b", "2"), ("c", "3"), ("d=e", "=4"), ("long", "12"), ("empty", "")]);
    }

    #[test]
    fn ids_and_bad_numbers() {
        let d = Config::default();
        assert!(d.rmb_tweak && d.lmb_tweak_with_item && d.lmb_tweak_without_item && d.wheel_tweak);
        assert_eq!((d.wheel_search_order, d.wheel_scroll_direction, d.scroll_item_scaling), (WheelSearchOrder::LastToFirst, WheelScrollDirection::Normal, ScrollItemScaling::Proportional));
        let c = Config::parse("RMBTweak=0\nWheelTweak=-3\nLMBTweakWithItem=1.5\nWheelSearchOrder=0\nWheelScrollDirection=9\nScrollItemScaling=2\nRMBTweak=0 \n");
        // 值末尾的空格不去掉，parseInt 认不出，用默认值
        assert!(c.rmb_tweak && c.wheel_tweak && c.lmb_tweak_with_item);
        assert_eq!((c.wheel_search_order, c.wheel_scroll_direction, c.scroll_item_scaling), (WheelSearchOrder::FirstToLast, WheelScrollDirection::InventoryPositionAwareInverted, ScrollItemScaling::AlwaysOne));
    }
}
