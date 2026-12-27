//! 选项界面一屏上有什么，和各种操作（openspec shaderpack-options 的 design.md D1、D2）。不碰显卡。
//! 照 Iris 82c5f0ad net/irisshaders/iris/gui/element/widget/*.java、shaderpack/option/menu/*.java。
//! 改动：Iris 的控件各自记着值，这里每次从包和一张改动表现算。

use crate::options::{OptionKind, ScreenElement, scan};
use crate::Pack;
use std::collections::BTreeMap;

/// 攒着没应用的改动：选项名 → 值（Iris 的 shaderPackOptionQueue）。
pub type Edits = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// 主屏是包名，子屏是子屏的名字
    pub title: String,
    /// 子屏有返回
    pub back: bool,
    pub columns: u32,
    pub cells: Vec<Cell>,
}

impl View {
    /// 一行一行的格子，一行 `columns` 个，最后一行可以不满。
    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        self.cells.chunks(self.columns.max(1) as usize)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Empty,
    /// 进子屏
    Link { screen: String, label: String, comment: Option<String> },
    /// `label` 是对上的预设的名字，对不上是 `None`
    Profile { label: Option<String>, comment: Option<String> },
    Option(OptionCell),
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionCell {
    pub name: String,
    pub label: String,
    pub control: Control,
    /// 和正在用的值不一样
    pub modified: bool,
    /// 是默认值
    pub default: bool,
    pub comment: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    Bool(bool),
    /// `text` 是显示的值，带前后缀
    List { text: String },
    /// `index` 是现在的值在可选值里排第几，不在里面是 `None`
    Slider { text: String, index: Option<usize>, count: usize },
}

/// 一屏的内容。`screen` 是子屏的名字，`None` 或者没有这个子屏是主屏。`lang` 是游戏的语言代码，例如 `zh_cn`。
pub fn view(pack: &Pack, screen: Option<&str>, edits: &Edits, lang: &str) -> View {
    let key = screen.filter(|s| !s.is_empty() && pack.screens.contains_key(*s)).unwrap_or("");
    let tr = |k: String| pack.lang.get(lang, &k).map(str::to_string);
    let now = pack.options.with(edits);
    let cell = |e: &ScreenElement| match e {
        ScreenElement::Empty => Cell::Empty,
        ScreenElement::Screen(s) => {
            Cell::Link { screen: s.clone(), label: tr(format!("screen.{s}")).unwrap_or_else(|| s.clone()), comment: tr(format!("screen.{s}.comment")) }
        }
        ScreenElement::Profile => {
            let name = scan(&pack.profiles, &now).current.map(|p| p.name.clone());
            Cell::Profile { label: name.map(|n| tr(format!("profile.{n}")).unwrap_or(n)), comment: tr("profile.comment".into()) }
        }
        ScreenElement::Option { name, slider } => {
            let Some(def) = pack.options.defs.get(name) else { return Cell::Empty };
            let value = now.value(name).unwrap_or_default();
            let control = match &def.kind {
                OptionKind::Bool { .. } => Control::Bool(value == "true"),
                OptionKind::String { allowed, .. } => {
                    // 有翻译的不加后缀（StringElementWidget.createValueLabel）
                    let shown = tr(format!("value.{name}.{value}")).unwrap_or_else(|| format!("{value}{}", tr(format!("suffix.{name}")).unwrap_or_default()));
                    let text = format!("{}{shown}", tr(format!("prefix.{name}")).unwrap_or_default());
                    match slider {
                        true => Control::Slider { text, index: allowed.iter().position(|a| *a == value), count: allowed.len() },
                        false => Control::List { text },
                    }
                }
            };
            Cell::Option(OptionCell {
                name: name.clone(),
                label: tr(format!("option.{name}")).unwrap_or_else(|| name.clone()),
                control,
                modified: pack.options.value(name).as_deref() != Some(value.as_str()),
                default: pack.options.default_value(name).as_deref() == Some(value.as_str()),
                comment: tr(format!("option.{name}.comment")),
            })
        }
    };
    let (columns, cells) = pack.screens.get(key).map_or((2, Vec::new()), |s| (s.columns.max(1), s.elements.iter().map(cell).collect()));
    let title = if key.is_empty() { pack.name.clone() } else { tr(format!("screen.{key}")).unwrap_or_else(|| key.to_string()) };
    View { title, back: !key.is_empty(), columns, cells }
}

/// 左键（`dir` 1）、右键（−1）点一个选项：开关反过来，取值换到下一个、上一个，到头绕回去。
pub fn step(pack: &Pack, edits: &mut Edits, name: &str, dir: i32) {
    let Some(def) = pack.options.defs.get(name) else { return };
    let now = pack.options.with(edits).value(name).unwrap_or_default();
    let next = match &def.kind {
        OptionKind::Bool { .. } => (now != "true").to_string(),
        OptionKind::String { allowed, .. } => {
            // 不在可选值里的当第一个（StringElementWidget.increment）
            let i = allowed.iter().position(|a| *a == now).unwrap_or(0) as i32;
            allowed[(i + dir).rem_euclid(allowed.len() as i32) as usize].clone()
        }
    };
    edits.insert(name.into(), next);
}

/// 按住 Shift 点：回到默认值。
pub fn reset(pack: &Pack, edits: &mut Edits, name: &str) {
    let default = match pack.options.defs.get(name).map(|d| &d.kind) {
        Some(OptionKind::Bool { default }) => default.to_string(),
        Some(OptionKind::String { default, .. }) => default.clone(),
        None => return,
    };
    edits.insert(name.into(), default);
}

/// 滑条拖到 `at`（0 到 1）：取第 `min(n − 1, ⌊at × n⌋)` 个值（SliderElementWidget.whileDragging）。
pub fn slide(pack: &Pack, edits: &mut Edits, name: &str, at: f32) {
    if let Some(OptionKind::String { allowed, .. }) = pack.options.defs.get(name).map(|d| &d.kind) {
        let i = ((at.clamp(0.0, 1.0) * allowed.len() as f32) as usize).min(allowed.len() - 1);
        edits.insert(name.into(), allowed[i].clone());
    }
}

/// 导入一张「选项名 → 值」的表：改过的先当成回到默认，再盖上表里的（Iris.queueShaderPackOptionsFromProperties）。
/// 包里没有的名字、不合法的布尔值不理。
pub fn import(pack: &Pack, values: &BTreeMap<String, String>) -> Edits {
    let mut edits: Edits = pack.options.changed.keys().filter_map(|k| Some((k.clone(), pack.options.default_value(k)?))).collect();
    let mut probe = pack.options.clone();
    edits.extend(values.iter().filter(|(k, v)| probe.set(k, v)).map(|(k, v)| (k.clone(), v.clone())));
    edits
}

/// 点预设：换到下一个（`dir` 1）、上一个（−1），预设里写了的选项都记进改动。没有预设时返回假。
pub fn profile(pack: &Pack, edits: &mut Edits, dir: i32) -> bool {
    let found = scan(&pack.profiles, &pack.options.with(edits));
    let Some(p) = (if dir < 0 { found.previous } else { found.next }) else { return false };
    edits.extend(p.values.iter().map(|(k, v)| (k.clone(), v.text())));
    true
}
