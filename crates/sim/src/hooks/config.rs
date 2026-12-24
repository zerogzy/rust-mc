//! 模组配置（openspec 变更 mod-config-commands，design.md D1～D3）。
//!
//! 照 NeoForge 26.3 `net/neoforged/neoforge/common/ModConfigSpec.java` 和 FML loader 12.0.17
//! `net/neoforged/fml/config/ConfigTracker.java`、`ModConfig.java`。
//! 改动：声明和加载分开，加载之前读到默认值（原件抛异常）；声明错误收集起来变成启动错误；重名的配置项也算错误（原件后一个盖掉前一个）；
//! 不监视文件、不同步、没有 `STARTUP` 类型（design.md Non-Goals）。

mod toml;

use super::{Hooks, Registrar};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use toml::{Entry, Table, Value, java_double};

/// 配置的类型（`ModConfig.Type`），决定默认的文件名和加载的先后。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConfigType {
    /// 只在客户端用：`<模组 id>-client.toml`。
    Client,
    /// 两边各自一份、不同步：`<模组 id>-local.toml`。
    Local,
    /// 服务器同步给客户端：`<模组 id>-synced.toml`。现在按普通文件读。
    Synced,
}

impl ConfigType {
    /// `ModConfig.Type.extension`
    fn extension(self) -> &'static str {
        match self {
            Self::Client => "client",
            Self::Local => "local",
            Self::Synced => "synced",
        }
    }
}

// ---------------- 句柄 ----------------

struct Cell<T> {
    default: T,
    loaded: OnceLock<T>,
}

/// 一个配置项的句柄：随时能读，能克隆进闭包。
pub struct ConfigValue<T>(Arc<Cell<T>>);

impl<T> Clone for ConfigValue<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> ConfigValue<T> {
    fn new(default: T) -> Self {
        Self(Arc::new(Cell { default, loaded: OnceLock::new() }))
    }

    /// 加载过就是文件里（改正以后）的值，没加载过是默认值。
    pub fn get(&self) -> &T {
        self.0.loaded.get().unwrap_or(&self.0.default)
    }
}

// ---------------- 值的类型 ----------------

mod sealed {
    use super::Value;

    /// 和文件里的值互相换。`from_raw` 认不出时是 None。
    pub trait Raw: Sized {
        fn to_raw(&self) -> Value;
        fn from_raw(v: &Value) -> Option<Self>;
    }
}
use sealed::Raw;

/// 能当配置项的值：`bool`、`i32`、`i64`、`f64`、`String`、元素是这些的 `Vec`。
pub trait ConfigSetting: Raw + Clone + Send + Sync + 'static {}

impl Raw for bool {
    fn to_raw(&self) -> Value {
        Value::Bool(*self)
    }
    /// `Builder.define(path, boolean)` 的校验：字符串 `"true"`、`"false"` 也认，不分大小写。
    fn from_raw(v: &Value) -> Option<Self> {
        match v {
            Value::Bool(b) => Some(*b),
            Value::Str(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Value::Str(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }
}
impl Raw for i32 {
    fn to_raw(&self) -> Value {
        Value::Int(*self as i64)
    }
    fn from_raw(v: &Value) -> Option<Self> {
        if let Value::Int(i) = v { i32::try_from(*i).ok() } else { None }
    }
}
impl Raw for i64 {
    fn to_raw(&self) -> Value {
        Value::Int(*self)
    }
    fn from_raw(v: &Value) -> Option<Self> {
        if let Value::Int(i) = v { Some(*i) } else { None }
    }
}
impl Raw for f64 {
    fn to_raw(&self) -> Value {
        Value::Float(*self)
    }
    fn from_raw(v: &Value) -> Option<Self> {
        if let Value::Float(f) = v { Some(*f) } else { None }
    }
}
impl Raw for String {
    fn to_raw(&self) -> Value {
        Value::Str(self.clone())
    }
    fn from_raw(v: &Value) -> Option<Self> {
        if let Value::Str(s) = v { Some(s.clone()) } else { None }
    }
}
impl<T: Raw> Raw for Vec<T> {
    fn to_raw(&self) -> Value {
        Value::List(self.iter().map(Raw::to_raw).collect())
    }
    fn from_raw(v: &Value) -> Option<Self> {
        if let Value::List(l) = v { l.iter().map(Raw::from_raw).collect() } else { None }
    }
}
impl ConfigSetting for bool {}
impl ConfigSetting for i32 {}
impl ConfigSetting for i64 {}
impl ConfigSetting for f64 {}
impl ConfigSetting for String {}
impl<T: ConfigSetting> ConfigSetting for Vec<T> {}

/// 能带范围的数字：`i32`、`i64`、`f64`。
pub trait ConfigNumber: ConfigSetting + Copy + PartialOrd {
    #[doc(hidden)]
    fn as_f64(self) -> f64;
    /// `Number.intValue`、`longValue`、`doubleValue`
    #[doc(hidden)]
    fn cast(v: Num) -> Self;
    /// Java 的 `toString`
    #[doc(hidden)]
    fn java(self) -> String;
    /// `Range.toString`：只有 `Integer` 把没有上限、下限写成 `> `、`< `。
    #[doc(hidden)]
    fn range(min: Self, max: Self) -> String {
        format!("{} ~ {}", min.java(), max.java())
    }
}

/// 文件里的数字。
#[doc(hidden)]
#[derive(Clone, Copy)]
pub enum Num {
    Int(i64),
    Float(f64),
}

impl Num {
    fn of(v: &Value) -> Option<Self> {
        match v {
            Value::Int(i) => Some(Self::Int(*i)),
            Value::Float(f) => Some(Self::Float(*f)),
            _ => None,
        }
    }
    fn as_f64(self) -> f64 {
        match self {
            Self::Int(i) => i as f64,
            Self::Float(f) => f,
        }
    }
}

impl ConfigNumber for i32 {
    fn as_f64(self) -> f64 {
        self as f64
    }
    fn cast(v: Num) -> Self {
        match v {
            Num::Int(i) => i as i32,
            Num::Float(f) => f as i32,
        }
    }
    fn java(self) -> String {
        self.to_string()
    }
    fn range(min: Self, max: Self) -> String {
        match (min, max) {
            (_, i32::MAX) => format!("> {min}"),
            (i32::MIN, _) => format!("< {max}"),
            _ => format!("{min} ~ {max}"),
        }
    }
}
impl ConfigNumber for i64 {
    fn as_f64(self) -> f64 {
        self as f64
    }
    fn cast(v: Num) -> Self {
        match v {
            Num::Int(i) => i,
            Num::Float(f) => f as i64,
        }
    }
    fn java(self) -> String {
        self.to_string()
    }
}
impl ConfigNumber for f64 {
    fn as_f64(self) -> f64 {
        self
    }
    fn cast(v: Num) -> Self {
        v.as_f64()
    }
    fn java(self) -> String {
        java_double(self)
    }
}

/// 能当配置项的枚举：文件里写名字，读的时候不分大小写（`EnumGetMethod.NAME_IGNORECASE`）。
pub trait ConfigEnum: Copy + PartialEq + Send + Sync + 'static {
    /// 全部的值，按声明的顺序。
    const VALUES: &'static [Self];
    fn name(self) -> &'static str;
}

// ---------------- 声明 ----------------

/// `ValueSpec`
struct ValueSpec {
    comment: Option<String>,
    test:Box<dyn Fn(&Value) -> bool + Send + Sync>,
    /// 值不合格时换成什么；None = 缺这一项。
    correct: Box<dyn Fn(Option<&Value>) -> Value + Send + Sync>,
    /// 把合格的值放进句柄。
    assign: Box<dyn Fn(&Value) + Send + Sync>,
}

enum Node {
    Value(ValueSpec),
    /// 分类：注释和里面的项。
    Level(Option<String>, Level),
}

#[derive(Default)]
struct Level(Vec<(String, Node)>);

/// `ModConfigSpec` 的入口，照原件的写法 `ModConfigSpec.Builder`。
pub struct ConfigSpec;

impl ConfigSpec {
    pub fn builder() -> ConfigBuilder {
        ConfigBuilder::default()
    }
}

/// `ModConfigSpec.Builder`。声明错误先记着，[`Registrar::register_config`] 时变成启动错误。
///
/// 名字里带 `.` 的分成多级（`a.b` 是表 `a` 里的 `b`）。
#[derive(Default)]
pub struct ConfigBuilder {
    spec: Level,
    path: Vec<String>,
    /// 攒着的注释（`BuilderContext.comment`）。
    comment: Vec<String>,
    /// 分类的注释（`levelComments`），结束时才放进树里：只有注释、没有配置项的分类不写进文件。
    levels: Vec<(Vec<String>, String)>,
    errors: Vec<String>,
}

impl ConfigBuilder {
    /// 给下一个配置项或分类加一行注释（写进文件是 `#` 直接接原文）；可以调几次，也可以自己带换行。
    pub fn comment(&mut self, text: &str) -> &mut Self {
        self.comment.push(text.to_string());
        self
    }

    /// `BuilderContext.buildComment`
    fn take_comment(&mut self, path: &[String]) -> Option<String> {
        if self.comment.is_empty() {
            return None;
        }
        let c = std::mem::take(&mut self.comment);
        if c.iter().all(|c| c.trim().is_empty()) {
            self.errors.push(format!("配置项 {} 的注释是空白的", path.join(".")));
            return None;
        }
        Some(c.join("\n"))
    }

    /// 进一级分类。攒着的注释给这个分类。
    pub fn push(&mut self, path: &str) -> &mut Self {
        self.path.extend(path.split('.').map(str::to_string));
        let path = self.path.clone();
        if let Some(c) = self.take_comment(&path) {
            self.levels.retain(|(p, _)| *p != path);
            self.levels.push((path, c));
        }
        self
    }

    /// 退一级。
    pub fn pop(&mut self) -> &mut Self {
        if self.path.pop().is_none() {
            self.errors.push("pop 比 push 多".into());
        }
        self
    }

    /// 所有声明最后都到这里（`define(List<String>, ValueSpec, Supplier)`）。
    fn add<T: Clone + Send + Sync + 'static>(
        &mut self,
        path: &str,
        default: (T, Value),
        read: impl Fn(&Value) -> Option<T> + Clone + Send + Sync + 'static,
        correct: impl Fn(Option<&Value>, &Value) -> Value + Send + Sync + 'static,
    ) -> ConfigValue<T> {
        let mut full = self.path.clone();
        full.extend(path.split('.').map(str::to_string));
        let name = full.join(".");
        let comment = self.take_comment(&full);
        let (default, raw) = default;
        let value = ConfigValue::new(default);
        // ModConfigSpec.validateSpec
        if read(&raw).is_none() {
            self.errors.push(format!("配置项 {name} 的默认值过不了自己的校验"));
        }
        let (test, cell) = (read.clone(), value.clone());
        let spec = ValueSpec {
            comment,
            test: Box::new(move |v| test(v).is_some()),
            correct: Box::new(move |v| correct(v, &raw)),
            assign: Box::new(move |v| {
                if let Some(v) = read(v) {
                    // 只加载一次；再加载值不变（design.md D1）
                    let _ = cell.0.loaded.set(v);
                }
            }),
        };
        if let Err(e) = self.spec.insert(&full, spec) {
            self.errors.push(e);
        }
        value
    }

    /// 没有范围的配置项；文件里类型不对就用默认值。
    pub fn define<T: ConfigSetting>(&mut self, path: &str, default: T) -> ConfigValue<T> {
        let raw = default.to_raw();
        self.add(path, (default, raw), |v| T::from_raw(v), |_, d| d.clone())
    }

    /// 有范围的数字（两头都含）；注释后面自动加 ` Default: ` 和 ` Range: ` 两行。没有上限写 `i32::MAX`、没有下限写 `i32::MIN`。
    pub fn define_in_range<T: ConfigNumber>(&mut self, path: &str, default: T, min: T, max: T) -> ConfigValue<T> {
        if min > max {
            self.errors.push(format!("配置项 {path} 的范围反了：{}", T::range(min, max)));
        }
        self.comment(&format!(" Default: {}", default.java()));
        self.comment(&format!(" Range: {}", T::range(min, max)));
        // Range.test：什么数字都按双精度比
        let inside = move |n: Num| min.as_f64() <= n.as_f64() && n.as_f64() <= max.as_f64();
        self.add(
            path,
            (default, default.to_raw()),
            move |v| Num::of(v).filter(|n| inside(*n)).map(T::cast),
            // Range.correct；NaN 和两头比都不成立，原样留下会一直不合格，用默认值
            move |v, d| match v.and_then(Num::of) {
                Some(n) if n.as_f64() < min.as_f64() => min.to_raw(),
                Some(n) if n.as_f64() > max.as_f64() => max.to_raw(),
                _ => d.clone(),
            },
        )
    }

    /// 只能是这几个值之一。
    pub fn define_in_list<T: ConfigSetting + PartialEq>(&mut self, path: &str, default: T, acceptable: &[T]) -> ConfigValue<T> {
        let (raw, ok) = (default.to_raw(), acceptable.to_vec());
        self.add(path, (default, raw), move |v| T::from_raw(v).filter(|v| ok.contains(v)), |_, d| d.clone())
    }

    /// 不许空的列表；`valid` 检查每个元素。
    pub fn define_list<T: ConfigSetting>(&mut self, path: &str, default: Vec<T>, valid: impl Fn(&T) -> bool + Send + Sync + 'static) -> ConfigValue<Vec<T>> {
        self.list(path, default, valid)
    }

    /// 可以空的列表。
    pub fn define_list_allow_empty<T: ConfigSetting>(&mut self, path: &str, default: Vec<T>, valid: impl Fn(&T) -> bool + Send + Sync + 'static) -> ConfigValue<Vec<T>> {
        self.list(path, default, valid)
    }

    /// `defineList(path, supplier, newElement, elementValidator, sizeRange)`
    fn list<T: ConfigSetting>(&mut self, path: &str, default: Vec<T>, valid: impl Fn(&T) -> bool + Send + Sync + 'static) -> ConfigValue<Vec<T>> {
        let raw = default.to_raw();
        let one = Arc::new(move |v: &Value| T::from_raw(v).filter(|v| valid(v)));
        let each = one.clone();
        self.add(
            path,
            (default, raw),
            // 校验只看每个元素：不许空的列表里写 [] 也算合格，个数只在改正时才看（照原件）
            move |v| if let Value::List(l) = v { l.iter().map(|v| each(v)).collect() } else { None },
            move |v, d| {
                let Some(Value::List(l)) = v else { return d.clone() };
                let kept: Vec<Value> = l.iter().filter(|v| one(v).is_some()).cloned().collect();
                if kept.is_empty() { d.clone() } else { Value::List(kept) }
            },
        )
    }

    /// 枚举；注释后面自动加 `Allowed Values: ` 一行。
    pub fn define_enum<T: ConfigEnum>(&mut self, path: &str, default: T) -> ConfigValue<T> {
        let names: Vec<&str> = T::VALUES.iter().map(|v| v.name()).collect();
        self.comment(&format!("Allowed Values: {}", names.join(", ")));
        let read = |v: &Value| {
            let Value::Str(s) = v else { return None };
            T::VALUES.iter().copied().find(|v| v.name().eq_ignore_ascii_case(s))
        };
        self.add(path, (default, Value::Str(default.name().to_string())), read, |_, d| d.clone())
    }

    /// 带校验函数的配置项（`define(path, default, Predicate)`）；类型不对、校验不过都用默认值。
    pub fn define_checked<T: ConfigSetting>(&mut self, path: &str, default: T, valid: impl Fn(&T) -> bool + Send + Sync + 'static) -> ConfigValue<T> {
        let (raw, valid) = (default.to_raw(), Arc::new(valid));
        self.add(path, (default, raw), move |v| T::from_raw(v).filter(|v| valid(v)), |_, d| d.clone())
    }

    /// 取值在运行时才知道的枚举（兼容桥用），值就是名字；别的同 [`define_enum`](Self::define_enum)。
    pub fn define_names(&mut self, path: &str, default: String, names: Vec<String>) -> ConfigValue<String> {
        self.comment(&format!("Allowed Values: {}", names.join(", ")));
        let read = move |v: &Value| {
            let Value::Str(s) = v else { return None };
            names.iter().find(|n| n.eq_ignore_ascii_case(s)).cloned()
        };
        let raw = default.to_raw();
        self.add(path, (default, raw), read, |_, d| d.clone())
    }

    /// `build()`：没用掉的注释是错误，分类的注释放进树里。
    fn build(mut self) -> Result<Level, Vec<String>> {
        if !self.comment.is_empty() {
            self.errors.push(format!("注释「{}」后面没有配置项", self.comment.join(" ")));
        }
        for (path, c) in std::mem::take(&mut self.levels) {
            self.spec.set_comment(&path, c);
        }
        if self.errors.is_empty() { Ok(self.spec) } else { Err(self.errors) }
    }
}

impl Level {
    fn find(&mut self, key: &str) -> Option<&mut Node> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, n)| n)
    }

    fn insert(&mut self, path: &[String], spec: ValueSpec) -> Result<(), String> {
        let name = path.join(".");
        let (last, levels) = path.split_last().expect("路径至少一段");
        let mut at = self;
        for k in levels {
            if at.find(k).is_none() {
                at.0.push((k.clone(), Node::Level(None, Level::default())));
            }
            match at.find(k) {
                Some(Node::Level(_, l)) => at = l,
                _ => return Err(format!("配置项 {name} 的上一级 {k} 已经是一个值")),
            }
        }
        if at.find(last).is_some() {
            return Err(format!("配置项 {name} 声明了两次"));
        }
        at.0.push((last.clone(), Node::Value(spec)));
        Ok(())
    }

    fn set_comment(&mut self, path: &[String], comment: String) {
        let Some((k, rest)) = path.split_first() else { return };
        if let Some(Node::Level(c, l)) = self.find(k) {
            if rest.is_empty() {
                *c = Some(comment);
            } else {
                l.set_comment(rest, comment);
            }
        }
    }

    /// `ModConfigSpec.correct`：把 `t` 改成合格的，返回有没有改过。
    fn correct(&self, t: &mut Table) -> bool {
        let mut changed = false;
        for (key, node) in &self.0 {
            if t.get_mut(key).is_none() {
                changed = true;
                let value = match node {
                    Node::Value(s) => (s.correct)(None),
                    Node::Level(..) => Value::Table(Table::default()),
                };
                t.0.push(Entry { key: key.clone(), comment: None, value });
            }
            let e = t.get_mut(key).expect("刚补上");
            let comment = match node {
                Node::Value(s) => {
                    if !(s.test)(&e.value) {
                        e.value = (s.correct)(Some(&e.value));
                        changed = true;
                    }
                    &s.comment
                }
                Node::Level(c, l) => {
                    if !matches!(e.value, Value::Table(_)) {
                        e.value = Value::Table(Table::default());
                        changed = true;
                    }
                    if let Value::Table(t) = &mut e.value {
                        changed |= l.correct(t);
                    }
                    c
                }
            };
            if !same_comment(e.comment.as_deref(), comment.as_deref()) {
                e.comment = comment.clone();
                changed = true;
            }
        }
        let n = t.0.len();
        t.0.retain(|e| self.0.iter().any(|(k, _)| *k == e.key));
        changed || t.0.len() != n
    }

    /// 把合格的值放进句柄。
    fn assign(&self, t: &mut Table) {
        for (key, node) in &self.0 {
            match (node, t.get_mut(key).map(|e| &mut e.value)) {
                (Node::Value(s), Some(v)) => (s.assign)(v),
                (Node::Level(_, l), Some(Value::Table(t))) => l.assign(t),
                _ => {}
            }
        }
    }
}

/// `stringsMatchNormalizingNewLines`
fn same_comment(a: Option<&str>, b: Option<&str>) -> bool {
    let (a, b) = (a.unwrap_or(""), b.unwrap_or(""));
    a.trim().is_empty() && b.trim().is_empty() || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

// ---------------- 登记 ----------------

struct ModConfig {
    ty: ConfigType,
    file: String,
    mod_id: &'static str,
    spec: Level,
}

type DirFn = Box<dyn Fn(&Path) + Send + Sync>;

/// 登记的全部配置，按注册顺序。
#[derive(Default)]
struct Configs {
    files: Vec<ModConfig>,
    dirs: Vec<DirFn>,
}

impl Registrar<'_> {
    /// `ModContainer.registerConfig(type, spec)`：文件名是 `<模组 id>-<类型小写>.toml`。
    pub fn register_config(&mut self, ty: ConfigType, spec: ConfigBuilder) {
        let file = format!("{}-{}.toml", self.mod_id(), ty.extension());
        self.register_config_as(ty, spec, &file);
    }

    /// `ModContainer.registerConfig(type, spec, fileName)`：自己起文件名（带后缀）。
    pub fn register_config_as(&mut self, ty: ConfigType, spec: ConfigBuilder, file: &str) {
        let mod_id = self.mod_id();
        let spec = match spec.build() {
            Ok(s) => s,
            Err(list) => {
                for e in list {
                    self.error(format!("模组 {mod_id}：配置 {file}：{e}"));
                }
                return;
            }
        };
        // ConfigTracker.trackConfig
        if let Some(old) = self.ext::<Configs>().files.iter().find(|c| c.file == file) {
            let old = old.mod_id;
            self.error(format!("配置文件 {file} 重名：模组 {mod_id} 和模组 {old} 都登记了"));
            return;
        }
        self.ext::<Configs>().files.push(ModConfig { ty, file: file.to_string(), mod_id, spec });
    }

    /// 加载配置时调一次，给配置目录的路径，模组自己读写别的格式的文件。在所有 toml 配置读完以后调。
    pub fn on_config_dir(&mut self, f: impl Fn(&Path) + Send + Sync + 'static) {
        self.ext::<Configs>().dirs.push(Box::new(f));
    }
}

// ---------------- 加载 ----------------

impl Hooks {
    /// 从目录 `dir` 加载全部模组的配置（`ConfigTracker.loadConfigs`）：目录没有就建，文件没有就按默认值生成，不对的备份后改正。
    /// 先 client、再 local、再 synced。写不了时返回错误，里面有文件名。整个进程里对一份 `Hooks` 只调一次；没有模组登记配置时什么也不做。
    pub fn load_configs(&self, dir: &Path) -> Result<(), String> {
        let Some(c) = self.ext::<Configs>() else { return Ok(()) };
        let mut files: Vec<&ModConfig> = c.files.iter().collect();
        files.sort_by_key(|c| c.ty);
        for f in files {
            f.load(dir)?;
        }
        for f in &c.dirs {
            f(dir);
        }
        Ok(())
    }
}

impl ModConfig {
    /// `ConfigTracker.loadConfig`
    fn load(&self, dir: &Path) -> Result<(), String> {
        let path = dir.join(&self.file);
        let fail = |what: &str, e: std::io::Error| format!("模组 {} 的配置文件 {} {what}：{e}", self.mod_id, path.display());
        let read = match std::fs::read(&path) {
            Ok(b) => String::from_utf8(b).map_err(|e| e.to_string()).and_then(|s| toml::parse(s.strip_prefix('\u{feff}').unwrap_or(&s))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut t = Table::default();
                self.spec.correct(&mut t);
                std::fs::create_dir_all(dir).map_err(|e| fail("建不了目录", e))?;
                write(&path, &t).map_err(|e| fail("写不了", e))?;
                self.spec.assign(&mut t);
                return Ok(());
            }
            Err(e) => Err(e.to_string()),
        };
        let (mut t, broken) = match read {
            Ok(t) => (t, false),
            Err(e) => {
                world::log::warn(format!("模组 {} 的配置文件 {} 读不懂，备份后按默认值重建：{e}", self.mod_id, self.file));
                (Table::default(), true)
            }
        };
        if self.spec.correct(&mut t) || broken {
            if !broken {
                world::log::warn(format!("模组 {} 的配置文件 {} 有不合法的地方，备份后改正", self.mod_id, self.file));
            }
            back_up(dir, &self.file);
            write(&path, &t).map_err(|e| fail("写不了", e))?;
        }
        self.spec.assign(&mut t);
        Ok(())
    }
}

/// `WritingMode.REPLACE_ATOMIC`：先写同目录的临时文件，再改名盖过去。
fn write(path: &Path, t: &Table) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".new.tmp");
    let tmp = std::path::PathBuf::from(tmp);
    std::fs::write(&tmp, toml::write(t))?;
    std::fs::rename(&tmp, path).inspect_err(|_| _ = std::fs::remove_file(&tmp))
}

/// `ConfigTracker.backUpConfig`：最多 5 份，`-1` 最新，旧的往后挪。备份不了只写警告，照样往下走（照原件）。
fn back_up(dir: &Path, file: &str) {
    const MAX: u32 = 5;
    let (stem, ext) = file.rsplit_once('.').unwrap_or((file, ""));
    let name = |i: u32| dir.join(format!("{stem}-{i}.{ext}.bak"));
    let go = || -> std::io::Result<()> {
        for i in (1..=MAX).rev() {
            if name(i).exists() {
                if i == MAX {
                    std::fs::remove_file(name(i))?;
                } else {
                    std::fs::rename(name(i), name(i + 1))?;
                }
            }
        }
        std::fs::copy(dir.join(file), name(1)).map(|_| ())
    };
    if let Err(e) = go() {
        world::log::warn(format!("配置文件 {file} 备份不了：{e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Env, ModDef, build};
    use super::*;

    /// 建一个登记了这份声明的模组有没有报错。
    fn errors(f: fn(&mut Registrar)) -> String {
        let m = ModDef { id: "cfg", deps: &[], init: f };
        build(&[&m], &Env::default()).err().unwrap_or_default()
    }

    fn text(b: ConfigBuilder) -> Vec<String> {
        let spec = b.build().expect("声明没有错");
        let mut t = Table::default();
        spec.correct(&mut t);
        toml::write(&t).lines().map(str::to_string).collect()
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Mode {
        Fast,
        Slow,
    }
    impl ConfigEnum for Mode {
        const VALUES: &'static [Self] = &[Mode::Fast, Mode::Slow];
        fn name(self) -> &'static str {
            match self {
                Mode::Fast => "FAST",
                Mode::Slow => "SLOW",
            }
        }
    }

    #[test]
    fn levels_and_comments() {
        let mut b = ConfigSpec::builder();
        b.comment("分类").push("a");
        b.define("x", 1);
        b.comment("里面").define("deep.y", "s".to_string());
        // 先 push 再 comment：注释落到下一个配置项上（Carry On 就这么写）
        b.push("late").comment("迟到的");
        b.comment("自己的").define("z", true);
        b.pop().pop();
        b.define_enum("mode", Mode::Slow);
        b.define_in_range("low", -5, i32::MIN, 0);
        b.define_in_range("big", 5i64, 0, i64::MAX);
        assert_eq!(
            text(b),
            [
                "#Allowed Values: FAST, SLOW", "mode = \"SLOW\"", "# Default: -5", "# Range: < 0", "low = -5", "# Default: 5", "# Range: 0 ~ 9223372036854775807", "big = 5", "",
                "#分类", "[a]", "\tx = 1", "", "\t[a.deep]", "\t\t#里面", "\t\ty = \"s\"", "", "\t[a.late]", "\t\t#迟到的", "\t\t#自己的", "\t\tz = true",
            ]
        );
    }

    #[test]
    fn declaration_errors() {
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.comment("  ").define("blank", 1);
            r.register_config(ConfigType::Client, b);
        }).contains("blank"));
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.pop();
            r.register_config(ConfigType::Client, b);
        }).contains("cfg"));
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.define_in_range("back", 1, 5, 0);
            r.register_config(ConfigType::Client, b);
        }).contains("back"));
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.define("a", 1);
            b.define("a.b", 1);
            r.register_config(ConfigType::Client, b);
        }).contains("a.b"));
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.define_in_list("one", 3, &[1, 2]);
            r.register_config(ConfigType::Client, b);
        }).contains("one"));
    }

    #[test]
    fn values_as_java_reads_them() {
        let mut b = ConfigSpec::builder();
        let flag = b.define("flag", false);
        let int = b.define_in_range("int", 1, 0, 10);
        let real = b.define_in_range("real", 0.5, 0.0, 1.0);
        let plain = b.define("plain", 0.5);
        let mode = b.define_enum("mode", Mode::Slow);
        let some = b.define_list("some", vec![1], |i| *i > 0);
        let spec = b.build().unwrap();
        // 字符串的 "TRUE" 算真；范围里的数字整数、小数混着写也行；没有范围的双精度项只认小数；枚举不分大小写
        let mut t = toml::parse("flag = \"TRUE\"\nint = 3.9\nreal = 1\nplain = 2\nmode = \"fast\"\nsome = [-1, -2]").unwrap();
        assert!(spec.correct(&mut t));
        spec.assign(&mut t);
        assert_eq!((*flag.get(), *int.get(), *real.get(), *plain.get(), *mode.get()), (true, 3, 1.0, 0.5, Mode::Fast));
        // 去完坏元素就空了：默认值
        assert_eq!(some.get(), &[1]);
        assert!(!spec.correct(&mut t), "改正过的再改正不变");
    }

    /// 带校验函数的、按名字的枚举：合格的留着，不合格的换成默认值。
    #[test]
    fn checked_values_and_named_enums() {
        let mut b = ConfigSpec::builder();
        let even = b.define_checked("even", 4, |i| i % 2 == 0);
        let odd = b.define_checked("odd", 1, |i| i % 2 == 1);
        let names = || vec!["FAST".to_string(), "SLOW".to_string()];
        let mode = b.define_names("mode", "SLOW".into(), names());
        let other = b.define_names("other", "SLOW".into(), names());
        let spec = b.build().unwrap();
        let mut t = toml::parse("even = 6\nodd = 6\nmode = \"fast\"\nother = \"none\"").unwrap();
        assert!(spec.correct(&mut t));
        let allowed = "#Allowed Values: FAST, SLOW";
        assert_eq!(toml::write(&t).lines().collect::<Vec<_>>(), ["even = 6", "odd = 1", allowed, "mode = \"fast\"", allowed, "other = \"SLOW\""]);
        spec.assign(&mut t);
        assert_eq!((*even.get(), *odd.get(), mode.get().as_str(), other.get().as_str()), (6, 1, "FAST", "SLOW"));
        // 默认值自己就过不了校验：声明错了
        assert!(errors(|r| {
            let mut b = ConfigSpec::builder();
            b.define_checked("bad", 3, |i| i % 2 == 0);
            r.register_config(ConfigType::Client, b);
        }).contains("bad"));
    }

    #[test]
    fn changed_comments_are_restored_and_low_numbers_clamped() {
        let mut b = ConfigSpec::builder();
        b.comment("说明");
        let n = b.define_in_range("n", 5, 1, 9);
        let spec = b.build().unwrap();
        let mut good = Table::default();
        spec.correct(&mut good);
        // 注释被改过：算要改正，改回来
        let mut t = toml::parse(&toml::write(&good).replace("说明", "别的")).unwrap();
        assert!(spec.correct(&mut t));
        assert_eq!(t, good);
        let mut t = toml::parse(&toml::write(&good).replace("n = 5", "n = -3")).unwrap();
        assert!(spec.correct(&mut t));
        spec.assign(&mut t);
        assert_eq!(*n.get(), 1);
    }

    #[test]
    fn nan_falls_back_to_the_default() {
        let mut b = ConfigSpec::builder();
        let real = b.define_in_range("real", 0.5, 0.0, 1.0);
        let spec = b.build().unwrap();
        let mut t = toml::parse("real = nan").unwrap();
        spec.correct(&mut t);
        spec.assign(&mut t);
        assert_eq!(*real.get(), 0.5);
        assert!(!spec.correct(&mut t));
    }

    #[test]
    fn a_value_where_a_level_should_be() {
        let mut b = ConfigSpec::builder();
        b.push("a");
        let x = b.define("x", 7);
        b.pop();
        let spec = b.build().unwrap();
        let mut t = toml::parse("a = 5").unwrap();
        assert!(spec.correct(&mut t));
        spec.assign(&mut t);
        assert_eq!(*x.get(), 7);
    }
}
