//! 选项：从源码里认、改写源码、预设、界面布局、选项文件。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/option/**。实时设置（RealtimeSettings）不做。

use crate::{ShaderProperties, err, props};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    Bool { default: bool },
    /// 默认值一定在 `allowed` 里
    String { default: String, allowed: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionDef {
    pub name: String,
    pub kind: OptionKind,
    /// 注释里 `[…]` 以外的说明
    pub comment: Option<String>,
}

impl OptionDef {
    fn same_default(&self, other: &OptionDef) -> bool {
        match (&self.kind, &other.kind) {
            (OptionKind::Bool { default: a }, OptionKind::Bool { default: b }) => a == b,
            (OptionKind::String { default: a, .. }, OptionKind::String { default: b, .. }) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionValue {
    Bool(bool),
    String(String),
}

impl OptionValue {
    /// 写进选项文件的样子。
    pub fn text(&self) -> String {
        match self {
            OptionValue::Bool(b) => b.to_string(),
            OptionValue::String(s) => s.clone(),
        }
    }
}

/// 包里的全部选项，和它们现在的值。
#[derive(Clone, Debug, Default)]
pub struct OptionSet {
    pub defs: BTreeMap<String, OptionDef>,
    /// 只存和默认不同的
    pub changed: BTreeMap<String, OptionValue>,
}

/// 一个预设，`profile.X` 引用已经展开。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub values: BTreeMap<String, OptionValue>,
    pub disabled_programs: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenElement {
    /// `<profile>`
    Profile,
    /// `<empty>`
    Empty,
    /// `[NAME]`
    Screen(String),
    Option { name: String, slider: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub columns: u32,
    pub elements: Vec<ScreenElement>,
}

impl OptionSet {
    /// 选项现在的值，写成源码里的样子（布尔是 `true`、`false`）。
    pub fn value(&self, name: &str) -> Option<String> {
        match self.changed.get(name) {
            Some(v) => Some(v.text()),
            None => self.default_value(name),
        }
    }

    pub fn default_value(&self, name: &str) -> Option<String> {
        Some(match &self.defs.get(name)?.kind {
            OptionKind::Bool { default } => default.to_string(),
            OptionKind::String { default, .. } => default.clone(),
        })
    }

    /// 盖上一张「选项名 → 值」的表以后的样子；不认识的名字、不合法的布尔值不理。
    pub fn with(&self, values: &BTreeMap<String, String>) -> OptionSet {
        let mut out = self.clone();
        for (k, v) in values {
            out.set(k, v);
        }
        out
    }

    /// 应用以后该写进选项文件的值：选项文件里的盖上攒着的改动；重置是全部回默认，改动也不要了
    /// （Iris.reload：先并进去再清空）。`file` 是 [`read_config`] 读到的。
    pub fn merged(&self, file: &BTreeMap<String, String>, edits: &BTreeMap<String, String>, reset: bool) -> OptionSet {
        let fresh = OptionSet { defs: self.defs.clone(), changed: BTreeMap::new() };
        if reset { fresh } else { fresh.with(file).with(edits) }
    }

    pub fn flag(&self, name: &str) -> bool {
        self.value(name).as_deref() == Some("true")
    }

    /// 改一个选项。不认识的选项、不合法的布尔值不理，返回假；改回默认值等于没改。
    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let Some(def) = self.defs.get(name) else { return false };
        let (v, same) = match &def.kind {
            OptionKind::Bool { default } => match value {
                "true" | "false" => (OptionValue::Bool(value == "true"), (value == "true") == *default),
                _ => return false,
            },
            OptionKind::String { default, .. } => (OptionValue::String(value.into()), value == default),
        };
        if same {
            self.changed.remove(name);
        } else {
            self.changed.insert(name.into(), v);
        }
        true
    }

    /// 从全部文件的源码里认选项。返回警告。
    pub(crate) fn find(files: &BTreeMap<String, Vec<String>>) -> (OptionSet, Vec<String>) {
        let mut found = Vec::new();
        let mut used = BTreeSet::new();
        for (file, lines) in files {
            for line in lines {
                match parse_line(line) {
                    Some(Parsed::Reference(n)) => drop(used.insert(n)),
                    Some(Parsed::Option(d)) => found.push((file, d)),
                    None => {}
                }
            }
        }
        let mut out = OptionSet::default();
        let mut bad: BTreeSet<String> = BTreeSet::new();
        let mut warnings = Vec::new();
        for (file, d) in found {
            if bad.contains(&d.name) || (matches!(d.kind, OptionKind::Bool { .. }) && !used.contains(&d.name)) {
                continue;
            }
            match out.defs.get_mut(&d.name) {
                None => drop(out.defs.insert(d.name.clone(), d)),
                // 只比默认值（MergedStringOption.merge）；可选值用先遇到的
                Some(old) if old.same_default(&d) => {
                    if old.comment.is_none() {
                        old.comment = d.comment;
                    }
                }
                Some(_) => {
                    warnings.push(format!("选项 {} 在几处写得不一样（其中一处是 {file}），不当选项", d.name));
                    out.defs.remove(&d.name);
                    bad.insert(d.name);
                }
            }
        }
        (out, warnings)
    }

    /// 把改过的选项写进源码。
    pub(crate) fn apply(&self, files: &mut HashMap<String, Vec<String>>) {
        if self.changed.is_empty() {
            return;
        }
        for line in files.values_mut().flatten() {
            let Some(Parsed::Option(d)) = parse_line(line) else { continue };
            let Some(v) = self.changed.get(&d.name) else { continue };
            let is_const = line.trim().starts_with("const");
            *line = match (&d.kind, v) {
                (OptionKind::Bool { default }, OptionValue::Bool(v)) if is_const => edit_const(line, &default.to_string(), &v.to_string()),
                (OptionKind::Bool { .. }, OptionValue::Bool(true)) => {
                    let t = line.trim_start();
                    t.strip_prefix("//").map_or(t, |t| t.trim_start_matches('/')).to_string()
                }
                (OptionKind::Bool { .. }, OptionValue::Bool(false)) => format!("//{line}"),
                (OptionKind::String { default, .. }, OptionValue::String(v)) if is_const => edit_const(line, default, v),
                (OptionKind::String { .. }, OptionValue::String(v)) => format!("#define {} {v} // OptionAnnotatedSource: Changed option", d.name),
                _ => continue,
            };
        }
    }
}

fn edit_const(line: &str, old: &str, new: &str) -> String {
    let (a, b) = line.split_at(line.find('=').unwrap_or(0));
    format!("{a}{}", b.replacen(old, new, 1))
}

enum Parsed {
    /// `#ifdef`、`#ifndef` 提到的名字
    Reference(String),
    Option(OptionDef),
}

/// `const` 选项的名单（OptionAnnotatedSource.VALID_CONST_OPTION_NAMES）。
fn const_allowed(name: &str) -> bool {
    const PLAIN: &[&str] = &[
        "shadowMapResolution", "shadowDistance", "voxelDistance", "shadowDistanceRenderMul", "entityShadowDistanceMul", "shadowIntervalSize",
        "generateShadowMipmap", "generateShadowColorMipmap", "shadowHardwareFiltering", "shadowtexMipmap", "shadowtexNearest",
        "wetnessHalflife", "drynessHalflife", "eyeBrightnessHalflife", "centerDepthHalflife", "sunPathRotation", "ambientOcclusionLevel",
        "superSamplingLevel", "noiseTextureResolution",
    ];
    if PLAIN.contains(&name) {
        return true;
    }
    // 带编号的：把那一位数字换成 #
    let Some(i) = name.find(|c: char| c.is_ascii_digit()) else { return false };
    let n = name.as_bytes()[i] - b'0';
    let shape = format!("{}#{}", &name[..i], &name[i + 1..]);
    match shape.as_str() {
        "shadowtex#Mipmap" | "shadowtex#Nearest" | "shadow#MinMagNearest" => n < 2,
        "shadowHardwareFiltering#" => n < 8,
        "shadowcolor#Mipmap" | "shadowColor#Mipmap" | "shadowcolor#Nearest" | "shadowColor#Nearest" | "shadowcolor#MinMagNearest"
        | "shadowColor#MinMagNearest" => n < 8,
        _ => false,
    }
}

/// ParsedString.java。
struct Cursor<'a>(&'a str);

impl<'a> Cursor<'a> {
    fn lit(&mut self, s: &str) -> bool {
        self.0.strip_prefix(s).map(|r| self.0 = r).is_some()
    }

    fn space(&mut self) -> bool {
        let t = self.0.trim_start();
        let took = t.len() < self.0.len();
        self.0 = t;
        took
    }

    fn comment(&mut self) -> bool {
        let took = self.lit("//");
        if took {
            self.0 = self.0.trim_start_matches('/');
        }
        took
    }

    fn take(&mut self, n: usize) -> &'a str {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }

    fn word(&mut self) -> Option<&'a str> {
        let n = self.0.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(self.0.len());
        (n > 0).then(|| self.take(n))
    }

    fn number(&mut self) -> Option<&'a str> {
        let b = self.0.as_bytes();
        let digit = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
        let mut n = 0;
        while n < b.len() && b[n].is_ascii() && (digit(n) || digit(n + 1)) {
            n += 1;
        }
        let v = &self.0[..n];
        if !v.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.')) || v.parse::<f32>().is_err() {
            return None;
        }
        if n + 1 < b.len() && matches!(b[n], b'f' | b'F') {
            n += 1;
        }
        Some(self.take(n))
    }

    fn value(&mut self) -> Option<&'a str> {
        self.number().or_else(|| self.word())
    }
}

fn parse_line(text: &str) -> Option<Parsed> {
    if !text.contains("const") && !text.contains('#') {
        return None;
    }
    let mut c = Cursor(text.trim());
    if c.lit("#ifdef") || c.lit("#ifndef") {
        if !c.space() {
            return None;
        }
        let name = c.word()?.to_string();
        c.space();
        return c.0.is_empty().then_some(Parsed::Reference(name));
    }
    if c.lit("const") {
        if !c.space() {
            return None;
        }
        let string = c.lit("int") || c.lit("float");
        if (!string && !c.lit("bool")) || !c.space() {
            return None;
        }
        let name = c.word()?;
        c.space();
        if !c.lit("=") {
            return None;
        }
        c.space();
        let value = c.value()?;
        c.space();
        if !c.lit(";") || !const_allowed(name) {
            return None;
        }
        c.space();
        let comment = if c.comment() {
            Some(c.0.trim())
        } else if c.0.is_empty() {
            None
        } else {
            return None;
        };
        if string {
            return string_option(name, value, comment?);
        }
        return match value {
            "true" | "false" => Some(bool_option(name, value == "true", comment)),
            _ => None,
        };
    }
    let commented = c.comment();
    c.space();
    if !c.lit("#define") || !c.space() {
        return None;
    }
    let name = c.word()?;
    let spaced = c.space();
    if c.0.is_empty() {
        return Some(bool_option(name, !commented, None));
    }
    if c.comment() {
        return Some(bool_option(name, !commented, Some(c.0.trim())));
    }
    if !spaced || commented {
        return None;
    }
    let value = c.value()?;
    c.space();
    if !c.comment() {
        return None;
    }
    string_option(name, value, c.0.trim())
}

fn bool_option(name: &str, default: bool, comment: Option<&str>) -> Parsed {
    let comment = comment.filter(|c| !c.is_empty()).map(str::to_string);
    Parsed::Option(OptionDef { name: name.into(), kind: OptionKind::Bool { default }, comment })
}

fn string_option(name: &str, default: &str, comment: &str) -> Option<Parsed> {
    let open = comment.find('[')?;
    let close = open + comment[open..].find(']')?;
    let mut allowed: Vec<String> = comment[open + 1..close].split_whitespace().map(str::to_string).collect();
    if !allowed.iter().any(|a| a == default) {
        allowed.push(default.into());
    }
    let comment = format!("{}{}", &comment[..open], &comment[close + 1..]).trim().to_string();
    let kind = OptionKind::String { default: default.into(), allowed };
    Some(Parsed::Option(OptionDef { name: name.into(), kind, comment: (!comment.is_empty()).then_some(comment) }))
}

/// 展开全部预设（ProfileSet.java）。
pub(crate) fn profiles(tree: &[(String, Vec<String>)], options: &OptionSet, warnings: &mut Vec<String>) -> crate::Result<Vec<Profile>> {
    let mut done: Vec<Profile> = Vec::new();
    for (name, _) in tree {
        profile(name, tree, options, warnings, &mut Vec::new(), &mut done)?;
    }
    // 按写的次序，不按展开的次序
    Ok(tree.iter().filter_map(|(n, _)| done.iter().find(|p| p.name == *n).cloned()).collect())
}

fn profile(
    name: &str,
    tree: &[(String, Vec<String>)],
    options: &OptionSet,
    warnings: &mut Vec<String>,
    stack: &mut Vec<String>,
    done: &mut Vec<Profile>,
) -> crate::Result<Profile> {
    if let Some(p) = done.iter().find(|p| p.name == name) {
        return Ok(p.clone());
    }
    if stack.iter().any(|s| s == name) {
        return err(format!("预设互相包含：{} → {name}", stack.join(" → ")));
    }
    let Some((_, items)) = tree.iter().find(|(n, _)| n == name) else {
        return err(format!("预设 {} 用到的 profile.{name} 不存在", stack.join(" → ")));
    };
    stack.push(name.into());
    let mut p = Profile { name: name.into(), values: BTreeMap::new(), disabled_programs: BTreeSet::new() };
    for item in items {
        let (k, v) = if let Some(prog) = item.strip_prefix("!program.") {
            p.disabled_programs.insert(prog.into());
            continue;
        } else if let Some(other) = item.strip_prefix("profile.") {
            let o = profile(other, tree, options, warnings, stack, done)?;
            p.values.extend(o.values);
            p.disabled_programs.extend(o.disabled_programs);
            continue;
        } else if let Some(k) = item.strip_prefix('!') {
            (k, "false")
        } else if let Some(kv) = item.split_once('=').or_else(|| item.split_once(':')) {
            kv
        } else if matches!(options.defs.get(item).map(|d| &d.kind), Some(OptionKind::Bool { .. })) {
            (item.as_str(), "true")
        } else {
            warnings.push(format!("预设 {name} 里的 {item} 不是开关选项"));
            continue;
        };
        let is_bool = matches!(options.defs.get(k).map(|d| &d.kind), Some(OptionKind::Bool { .. }) | None);
        let v = match v {
            "true" | "false" if is_bool => OptionValue::Bool(v == "true"),
            v => OptionValue::String(v.into()),
        };
        p.values.insert(k.into(), v);
    }
    stack.pop();
    done.push(p.clone());
    Ok(p)
}

/// 选项的值对上哪个预设，和它的下一个、上一个（ProfileSet.scan）。
pub struct Scan<'a> {
    pub current: Option<&'a Profile>,
    /// 没有预设时是 `None`
    pub next: Option<&'a Profile>,
    pub previous: Option<&'a Profile>,
}

/// 约束多的先比（一样多的按写的次序），没有定义的选项不算。一个也对不上时下一个是排最前的，上一个是排最后的。
pub fn scan<'a>(profiles: &'a [Profile], options: &OptionSet) -> Scan<'a> {
    let mut order: Vec<&Profile> = profiles.iter().collect();
    order.sort_by_key(|p| std::cmp::Reverse(p.values.len()));
    let hit = |p: &&Profile| p.values.iter().all(|(k, v)| options.value(k).is_none_or(|now| now == v.text()));
    let n = order.len();
    match order.iter().position(|p| hit(p)) {
        Some(i) => Scan { current: Some(order[i]), next: Some(order[(i + 1) % n]), previous: Some(order[(i + n - 1) % n]) },
        None => Scan { current: None, next: order.first().copied(), previous: order.last().copied() },
    }
}

pub(crate) fn current_profile(profiles: &[Profile], options: &OptionSet) -> Option<String> {
    scan(profiles, options).current.map(|p| p.name.clone())
}

/// 界面布局（OptionMenuContainer.java）。主屏的键是空串。
pub(crate) fn screens(sp: &ShaderProperties, options: &OptionSet, warnings: &mut Vec<String>) -> BTreeMap<String, Screen> {
    let star = vec!["*".to_string()];
    let mut list = vec![(String::new(), sp.screen.as_ref().unwrap_or(&star), sp.screen_columns)];
    list.extend(sp.screens.iter().map(|(k, v)| (k.clone(), v, sp.screens_columns.get(k).copied())));
    let mut unused: BTreeSet<&String> = options.defs.keys().collect();
    for item in list.iter().flat_map(|l| l.1) {
        unused.remove(item);
    }
    let option = |name: &str| ScreenElement::Option { name: name.into(), slider: sp.sliders.iter().any(|s| s == name) };
    let mut out = BTreeMap::new();
    for (key, items, columns) in list {
        let mut elements = Vec::new();
        for item in items {
            match item.as_str() {
                "*" => elements.extend(std::mem::take(&mut unused).into_iter().map(|n| option(n))),
                "<empty>" => elements.push(ScreenElement::Empty),
                // 没有预设时这一格不留空位
                "<profile>" if sp.profiles.is_empty() => {}
                "<profile>" => elements.push(ScreenElement::Profile),
                s if s.starts_with('[') && s.ends_with(']') => elements.push(ScreenElement::Screen(s[1..s.len() - 1].into())),
                s if options.defs.contains_key(s) => elements.push(option(s)),
                s => {
                    let at = if key.is_empty() { "screen".to_string() } else { format!("screen.{key}") };
                    warnings.push(format!("{at} 里的 {s} 不是选项"));
                    elements.push(ScreenElement::Empty);
                }
            }
        }
        let columns = columns.unwrap_or(if elements.len() > 18 { 3 } else { 2 });
        out.insert(key, Screen { columns, elements });
    }
    out
}

/// 读选项文件；没有文件是空的。
pub fn read_config(path: &std::path::Path) -> crate::Result<BTreeMap<String, String>> {
    match std::fs::read(path) {
        Ok(b) => Ok(props::parse(&String::from_utf8_lossy(&b)).into_iter().collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => err(format!("读选项文件 {} 出错：{e}", path.display())),
    }
}

/// 导出：把已经应用的（选项文件 `from` 里的，没有就是空的）另写一份到 `to`。
pub fn export_config(from: &std::path::Path, to: &std::path::Path) -> crate::Result<()> {
    let v = read_config(from)?;
    std::fs::write(to, props::write(v.iter().map(|(k, v)| (k.as_str(), v.as_str())))).or_else(|e| err(format!("写 {} 出错：{e}", to.display())))
}

/// 写选项文件，只写和默认不同的；全是默认值时删掉文件（照 Iris.tryUpdateConfigPropertiesFile）。
pub fn write_config(path: &std::path::Path, options: &OptionSet) -> crate::Result<()> {
    let r = if options.changed.is_empty() {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        let v: Vec<(&str, String)> = options.changed.iter().map(|(k, v)| (k.as_str(), v.text())).collect();
        // 先写旁边再换过去，断电不留半个文件
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, props::write(v.iter().map(|(k, v)| (*k, v.as_str())))).and_then(|_| std::fs::rename(&tmp, path))
    };
    r.or_else(|e| err(format!("写选项文件 {} 出错：{e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Option<OptionDef> {
        match parse_line(line) {
            Some(Parsed::Option(d)) => Some(d),
            _ => None,
        }
    }

    #[test]
    fn lines() {
        let d = one("  #define D -0.5f //[0.25 1] 说明").unwrap();
        assert_eq!(d.kind, OptionKind::String { default: "-0.5f".into(), allowed: vec!["0.25".into(), "1".into(), "-0.5f".into()] });
        assert_eq!(d.comment.as_deref(), Some("说明"));
        assert_eq!(one("///#define X// c").unwrap().kind, OptionKind::Bool { default: false });
        for no in ["//#define D 2 // [1 2]", "#define D 2", "#define D(x) x // [1]", "#define D a+b // [1]", "const vec2 shadowDistance = 1; // [1]", "x #define D"] {
            assert!(one(no).is_none(), "{no}");
        }
        assert!(one("const bool shadowtex1Nearest = true;").is_some());
        assert!(one("const bool shadowtex2Nearest = true;").is_none());
    }

    #[test]
    fn edits() {
        let mut o = OptionSet::default();
        for l in ["#define A", "//#define B // x", "const float shadowDistance = 1.0; // [1.0 2.0]"] {
            let d = one(l).unwrap();
            o.defs.insert(d.name.clone(), d);
        }
        assert!(o.set("A", "false") && o.set("B", "true") && o.set("shadowDistance", "2.0") && !o.set("C", "1") && !o.set("A", "2"));
        let mut f = HashMap::from([("f".to_string(), ["  #define A", " //#define B // x", "const float shadowDistance = 1.0; // [1.0 2.0]"].map(String::from).to_vec())]);
        o.apply(&mut f);
        assert_eq!(f["f"], ["//  #define A", "#define B // x", "const float shadowDistance = 2.0; // [1.0 2.0]"]);
        assert!(o.set("A", "true") && !o.changed.contains_key("A"));
    }
}
