//! 数值提供器（openspec 变更 commands-chat，design.md D5），照原版 26.3 `world/level/storage/loot/providers/number`
//! 的 28 种浮点、23 种整数：数据包 `data/<命名空间>/context_float_provider`、`context_int_provider`，和 `compute` 命令里直接写的。
//!
//! 两种共用一个 [`Num`]，按哪种读出来就按哪种算；和谓词（`conditions.rs`）互相引用，一起放在 [`Numbers`]。
//! 改动：读的时候就查引用，缺的、绕回自己的不载入（原版是整个数据包载入失败）；`inputs` 不能写标签；维度属性引擎没有，算到它就是算不出来。

use super::conditions::{self, Cond};
use super::function::TagBook;
use super::nbt::Tag;
use super::path::NbtPath;
use super::scoreboard::Scoreboard;
use modjar::pack::Pack;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use world::BlockId;
use world::Identifier;

/// 算不出来的原因（`ArithmeticException` 的说明）。
pub(crate) type Bad = String;
type Val<T> = Result<T, Bad>;
type Read<T> = Result<T, String>;

/// 写的是名字，还是直接写的内容（`Holder`）。
#[derive(Clone, Debug)]
pub(crate) enum Ref<T> {
    Name(String),
    Inline(Box<T>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Un {
    Abs,
    Ceil,
    Cos,
    Floor,
    Negate,
    Round,
    Sin,
    Sqrt,
    Truncate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Bin {
    Sub,
    Mod,
    Div,
    Pow,
    FloorMod,
    FloorDiv,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Agg {
    Avg,
    Length,
    Max,
    Min,
    Mul,
    Add,
}

type R = Ref<Num>;

/// 一个提供器。
#[derive(Clone, Debug)]
pub(crate) enum Num {
    Float(f32),
    Int(i32),
    Un(Un, R),
    Bin(Bin, R, R),
    Agg(Agg, Vec<R>),
    /// `from_int`、`from_float`：输入是另一种。
    Convert(R),
    Uniform(R, R),
    Weighted(Vec<(u32, R)>),
    /// `number_dispatcher`、`conditional`：第一个满足的；都不满足用后面那个，没写是 0。
    Pick(Vec<(Ref<Cond>, R)>, Option<R>),
    Storage { id: String, path: Arc<NbtPath>, fallback: Option<R> },
    Score { target: Target, objective: String, fallback: Option<R> },
    /// 次数是整数，概率是浮点。
    Binomial(R, R),
    /// `enchantment_level`：命令里没有附魔等级，原版当 0 级算；0 级算不出来是 None。
    Level(Option<f32>),
    /// 维度属性，引擎没有。
    Attribute(String),
}

/// `ScoreboardNameProvider`
#[derive(Clone, Debug)]
pub(crate) enum Target {
    Fixed(String),
    Context(Who),
}

/// `LootContext.EntityTarget`；命令里只会有前两个。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Who {
    This,
    Target,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Float,
    Int,
    Predicate,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Float, Kind::Int, Kind::Predicate];
    /// 注册表的名字，也是数据包里的目录。
    pub fn folder(self) -> &'static str {
        ["context_float_provider", "context_int_provider", "predicate"][self as usize]
    }
}

/// 能变成浮点的维度属性（`EnvironmentAttributes` 里类型是 `FLOAT`、`ANGLE_DEGREES` 的）。
const FLOAT_ATTRIBUTES: [&str; 18] = [
    "gameplay/creature_world_gen_spawn_probability",
    "visual/fog_start_distance",
    "visual/fog_end_distance",
    "visual/sky_fog_end_distance",
    "visual/cloud_fog_end_distance",
    "visual/water_fog_start_distance",
    "visual/water_fog_end_distance",
    "visual/cloud_height",
    "visual/sun_angle",
    "visual/moon_angle",
    "visual/star_angle",
    "visual/star_brightness",
    "visual/sky_light_factor",
    "audio/music_volume",
    "gameplay/sky_light_level",
    "gameplay/turtle_egg_hatch_chance",
    "gameplay/surface_slime_spawn_chance",
    "gameplay/cat_waking_up_gift_chance",
];

/// 读好的提供器和谓词。
#[derive(Clone, Default)]
pub(crate) struct Numbers {
    float: BTreeMap<String, Num>,
    int: BTreeMap<String, Num>,
    predicate: BTreeMap<String, Cond>,
}

/// 算的时候能看到的东西（`LootContext`）。
pub(crate) struct NumCtx<'a> {
    /// 炉子自动求值时限制展开量和嵌套层数。命令沿用原来的求值方式。
    pub budget: Option<(u32, u32)>,
    /// 标签和别的提供器。
    pub book: &'a TagBook,
    pub scoreboard: &'a Scoreboard,
    pub storage: &'a BTreeMap<String, Tag>,
    /// 执行者、`entity` 选的目标在记分板上的名字。
    pub this: Option<String>,
    pub target: Option<String>,
    /// `block` 选的那一格。
    pub block: Option<BlockId>,
    pub clock: i64,
    pub raining: bool,
    pub thundering: bool,
    /// 随机数的状态。
    pub random: u64,
}

// ---------------- 读 ----------------

/// `byNameCodec`：没写命名空间的补上。
pub(super) fn type_of(t: &Tag) -> Read<&str> {
    let s = field(t, "type")?.as_str().ok_or("type 不是名字")?;
    Ok(s.strip_prefix("minecraft:").unwrap_or(s))
}

pub(super) fn field<'t>(t: &'t Tag, k: &str) -> Read<&'t Tag> {
    opt(t, k).ok_or_else(|| format!("没有 {k}"))
}

pub(super) fn opt<'t>(t: &'t Tag, k: &str) -> Option<&'t Tag> {
    t.as_compound()?.get(k)
}

pub(super) fn text(t: &Tag, k: &str) -> Read<String> {
    Ok(field(t, k)?.as_str().ok_or_else(|| format!("{k} 不是字"))?.to_string())
}

pub(super) fn id_of(s: &str) -> Read<String> {
    Identifier::try_parse(s).map(|i| i.as_str().to_string()).ok_or_else(|| format!("名字 {s} 不合格"))
}

/// 名字或者直接写的内容（`RegistryFileCodec`）。
pub(super) fn reference<T>(t: &Tag, inline: impl Fn(&Tag) -> Read<T>) -> Read<Ref<T>> {
    match t.as_str() {
        Some(s) => id_of(s).map(Ref::Name),
        None => inline(t).map(|v| Ref::Inline(Box::new(v))),
    }
}

/// 一个或者一列（`HolderSetCodec`）。`validateHolderSet`：至少一个。
pub(super) fn list<T>(t: &Tag, k: &str, inline: impl Fn(&Tag) -> Read<T>) -> Read<Vec<Ref<T>>> {
    let v = match field(t, k)? {
        Tag::List(l) => l.iter().map(|t| reference(t, &inline)).collect::<Read<Vec<_>>>()?,
        t if t.as_str().is_some_and(|s| s.starts_with('#')) => return Err(format!("{k} 写了标签，引擎还不认")),
        t => vec![reference(t, &inline)?],
    };
    if v.is_empty() { Err(format!("{k} 是空的")) } else { Ok(v) }
}

fn real(t: &Tag, k: &str) -> Read<f32> {
    field(t, k)?.as_f64().map(|v| v as f32).ok_or_else(|| format!("{k} 不是数"))
}

impl Num {
    /// `ContextFloatProviders.DIRECT_CODEC`、`ContextIntProviders.DIRECT_CODEC`
    pub fn read(t: &Tag, kind: Kind) -> Read<Num> {
        let float = kind == Kind::Float;
        let constant = |t: &Tag| Some(if float { Num::Float(t.as_f64()? as f32) } else { Num::Int(int_value(t)?) });
        if let Some(c) = constant(t) {
            return Ok(c);
        }
        let get = |k: &str| reference(field(t, k)?, |t| Num::read(t, kind));
        let maybe = |k: &str| opt(t, k).map(|t| reference(t, |t| Num::read(t, kind))).transpose();
        let as_kind = |k: &str, kind| reference(field(t, k)?, |t| Num::read(t, kind));
        let un = |op| Ok(Num::Un(op, get("input")?));
        let bin = |op| Ok(Num::Bin(op, get("left")?, get("right")?));
        let agg = |op| Ok(Num::Agg(op, list(t, "inputs", |t| Num::read(t, kind))?));
        match (type_of(t)?, float) {
            ("constant", _) => constant(field(t, "value")?).ok_or_else(|| "value 不是数".into()),
            ("abs", _) => un(Un::Abs),
            ("negate", _) => un(Un::Negate),
            ("ceil", true) => un(Un::Ceil),
            ("cos", true) => un(Un::Cos),
            ("floor", true) => un(Un::Floor),
            ("round", true) => un(Un::Round),
            ("sin", true) => un(Un::Sin),
            ("sqrt", true) => un(Un::Sqrt),
            ("truncate", true) => un(Un::Truncate),
            ("sub", _) => bin(Bin::Sub),
            ("mod", _) => bin(Bin::Mod),
            ("div", _) => bin(Bin::Div),
            ("floor_mod", false) => bin(Bin::FloorMod),
            ("floor_div", false) => bin(Bin::FloorDiv),
            ("pow", _) => Ok(Num::Bin(Bin::Pow, get("base")?, get("exponent")?)),
            ("avg", _) => agg(Agg::Avg),
            ("length", true) => agg(Agg::Length),
            ("max", _) => agg(Agg::Max),
            ("min", _) => agg(Agg::Min),
            ("mul", _) => agg(Agg::Mul),
            ("add", _) => agg(Agg::Add),
            ("from_int", true) => Ok(Num::Convert(as_kind("input", Kind::Int)?)),
            ("from_float", false) => Ok(Num::Convert(as_kind("input", Kind::Float)?)),
            ("uniform", _) => Ok(Num::Uniform(get("min")?, get("max")?)),
            ("binomial", false) => Ok(Num::Binomial(get("n")?, as_kind("p", Kind::Float)?)),
            ("weighted_list", _) => {
                let Tag::List(l) = field(t, "distribution")? else { return Err("distribution 不是一列".into()) };
                let one = |e: &Tag| {
                    let w = int_value(field(e, "weight")?).filter(|w| *w >= 0).ok_or("weight 要是不小于 0 的整数")?;
                    Ok((w as u32, reference(field(e, "data")?, |t| Num::read(t, kind))?))
                };
                let v = l.iter().map(one).collect::<Read<Vec<_>>>()?;
                // `WeightedList.nonEmptyCodec`，加起来是 0 的没法抽
                match v.iter().map(|e| e.0 as u64).sum::<u64>() {
                    0 => Err("distribution 是空的".into()),
                    n if n > i32::MAX as u64 => Err("distribution 的权重加起来太大".into()),
                    _ => Ok(Num::Weighted(v)),
                }
            }
            ("conditional", _) => Ok(Num::Pick(vec![(reference(field(t, "condition")?, Cond::read)?, get("on_true")?)], maybe("on_false")?)),
            ("number_dispatcher", _) => {
                let Tag::List(l) = field(t, "cases")? else { return Err("cases 不是一列".into()) };
                let one = |e: &Tag| Ok((reference(field(e, "condition")?, Cond::read)?, reference(field(e, "value")?, |t| Num::read(t, kind))?));
                Ok(Num::Pick(l.iter().map(one).collect::<Read<_>>()?, maybe("default")?))
            }
            ("storage", _) => {
                let path = NbtPath::parse(&text(t, "path")?).map_err(|_| "path 不是合格的 NBT 路径")?;
                Ok(Num::Storage { id: id_of(&text(t, "storage")?)?, path: Arc::new(path), fallback: maybe("fallback")? })
            }
            ("score", false) => Ok(Num::Score { target: Target::read(field(t, "target")?)?, objective: text(t, "score")?, fallback: maybe("fallback")? }),
            ("enchantment_level", true) => level_zero(field(t, "amount")?).map(Num::Level),
            ("environment_attribute", float) => {
                let id = id_of(&text(t, "attribute")?)?;
                // 26.3 没有一个属性是整数的
                if float && id.strip_prefix("minecraft:").is_some_and(|n| FLOAT_ATTRIBUTES.contains(&n)) {
                    Ok(Num::Attribute(id))
                } else {
                    Err(format!("没有 {id} 这个属性，或者它不能当数用"))
                }
            }
            (k, _) => Err(format!("没有 {k} 这种提供器")),
        }
    }

    /// 引用了哪些名字。
    fn refs(&self, kind: Kind, out: &mut BTreeSet<(Kind, String)>) {
        let mut on = |r: &R, k: Kind| match r {
            Ref::Name(n) => {
                out.insert((k, n.clone()));
            }
            Ref::Inline(n) => n.refs(k, out),
        };
        let other = if kind == Kind::Float { Kind::Int } else { Kind::Float };
        match self {
            Num::Float(_) | Num::Int(_) | Num::Level(_) | Num::Attribute(_) => {}
            Num::Un(_, a) => on(a, kind),
            Num::Bin(_, a, b) | Num::Uniform(a, b) => [a, b].into_iter().for_each(|r| on(r, kind)),
            Num::Agg(_, l) => l.iter().for_each(|r| on(r, kind)),
            Num::Convert(a) => on(a, other),
            Num::Weighted(l) => l.iter().for_each(|(_, r)| on(r, kind)),
            Num::Binomial(n, p) => {
                on(n, Kind::Int);
                on(p, Kind::Float);
            }
            Num::Storage { fallback, .. } | Num::Score { fallback, .. } => fallback.iter().for_each(|r| on(r, kind)),
            Num::Pick(cases, rest) => {
                cases.iter().map(|c| &c.1).chain(rest).for_each(|r| on(r, kind));
                cases.iter().for_each(|c| conditions::refs_of(&c.0, out));
            }
        }
    }
}

/// 引用里的名字，谓词那边也用。
pub(super) fn refs_of(r: &Ref<Num>, kind: Kind, out: &mut BTreeSet<(Kind, String)>) {
    match r {
        Ref::Name(n) => {
            out.insert((kind, n.clone()));
        }
        Ref::Inline(n) => n.refs(kind, out),
    }
}

impl Target {
    fn read(t: &Tag) -> Read<Self> {
        if let Some(s) = t.as_str() {
            return Who::read(s).map(Target::Context);
        }
        match type_of(t)? {
            "fixed" => text(t, "name").map(Target::Fixed),
            "context" => Who::read(&text(t, "target")?).map(Target::Context),
            k => Err(format!("没有 {k} 这种记分名")),
        }
    }
}

impl Who {
    pub fn read(s: &str) -> Read<Self> {
        match s {
            "this" => Ok(Who::This),
            "target_entity" => Ok(Who::Target),
            "attacker" | "direct_attacker" | "attacking_player" | "interacting_entity" => Ok(Who::Other),
            _ => Err(format!("没有 {s} 这种目标")),
        }
    }
}

/// `Number.intValue`：小数往 0 取整、超出的夹住，长整数截掉高位。
fn int_value(t: &Tag) -> Option<i32> {
    match t {
        Tag::Long(v) => Some(*v as i32),
        t => t.as_f64().map(|v| v as i32),
    }
}

/// `LevelBasedValue.calculate(0)`；`lookup` 在 0 级时原版越界。
fn level_zero(t: &Tag) -> Read<Option<f32>> {
    if let Some(v) = t.as_f64() {
        return Ok(Some(v as f32));
    }
    let sub = |k: &str| level_zero(field(t, k)?);
    let both = |a: Option<f32>, b: Option<f32>, f: fn(f32, f32) -> f32| a.zip(b).map(|(a, b)| f(a, b));
    Ok(match type_of(t)? {
        "clamped" => {
            let (min, max) = (real(t, "min")?, real(t, "max")?);
            if max <= min {
                return Err("max 要比 min 大".into());
            }
            sub("value")?.map(|v| if v < min { min } else { v.min(max) })
        }
        "fraction" => both(sub("numerator")?, sub("denominator")?, |n, d| if d == 0.0 { 0.0 } else { n / d }),
        "levels_squared" => Some(real(t, "added")?),
        "linear" => Some(real(t, "base")? - real(t, "per_level_above_first")?),
        "exponent" => both(sub("base")?, sub("power")?, |b, p| (b as f64).powf(p as f64) as f32),
        "lookup" => {
            let Tag::List(l) = field(t, "values")? else { return Err("values 不是一列".into()) };
            if l.iter().any(|v| v.as_f64().is_none()) {
                return Err("values 里有不是数的".into());
            }
            sub("fallback")?;
            None
        }
        k => return Err(format!("没有 {k} 这种按等级的数")),
    })
}

/// json 换成 NBT，两边用同一个读法。
pub(super) fn tag_of(v: &serde_json::Value) -> Tag {
    use serde_json::Value;
    match v {
        Value::Null => Tag::compound(),
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i32::try_from(i).map_or(Tag::Long(i), Tag::Int),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(l) => Tag::List(l.iter().map(tag_of).collect()),
        Value::Object(m) => Tag::Compound(m.iter().map(|(k, v)| (k.clone(), tag_of(v))).collect()),
    }
}

enum Entry {
    Num(Num),
    Cond(Cond),
}

/// 官方 jar 里的三种文件：(种类, id, 内容)。
type Files = Arc<Vec<(Kind, String, Vec<u8>)>>;

/// 从官方 jar 读一次，记着。
fn vanilla_files(jar: &Path) -> Files {
    static READ: OnceLock<Mutex<HashMap<PathBuf, Files>>> = OnceLock::new();
    let mut read = READ.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = read.get(jar) {
        return f.clone();
    }
    let files: Files = match Pack::open(jar) {
        Ok(p) => Arc::new(files_of(&p)),
        Err(e) => {
            world::log::warn(format!("{e}：没有原版自带的数值提供器"));
            Files::default()
        }
    };
    read.insert(jar.to_path_buf(), files.clone());
    files
}

fn files_of(p: &Pack) -> Vec<(Kind, String, Vec<u8>)> {
    Kind::ALL.into_iter().flat_map(|k| p.data(k.folder(), ".json").filter_map(move |(id, f)| Some((k, id, p.read(&f)?)))).collect()
}

impl Numbers {
    /// 读启用的包里的；`jar` 是官方 jar（`vanilla` 包没启用时不给）。读坏的写日志。
    pub fn load(jar: Option<&Path>, packs: &[Pack], vanilla_at: Option<usize>) -> Self {
        let vanilla = jar.map(vanilla_files).unwrap_or_default();
        // 同名的后读的盖掉先读的
        let mut raw: BTreeMap<(Kind, String), Vec<u8>> = BTreeMap::new();
        for i in 0..=packs.len() {
            if vanilla_at == Some(i) {
                raw.extend(vanilla.iter().map(|(k, id, b)| ((*k, id.clone()), b.clone())));
            }
            if let Some(p) = packs.get(i) {
                raw.extend(files_of(p).into_iter().map(|(k, id, b)| ((k, id), b)));
            }
        }
        let mut wait: BTreeMap<(Kind, String), (Entry, BTreeSet<(Kind, String)>)> = BTreeMap::new();
        let bad = |key: &(Kind, String), why: String| {
            // 引擎还没有的谓词很多，没有提供器用到就不说
            if key.0 != Kind::Predicate || !why.starts_with("引擎还没有") {
                world::log::warn(format!("数据包的 {} {} 没有载入：{why}", key.0.folder(), key.1));
            }
        };
        for (key, bytes) in raw {
            let json = serde_json::from_slice(modjar::strip_bom(&bytes)).map_err(|e| e.to_string());
            let mut refs = BTreeSet::new();
            let read = json.and_then(|j| {
                let t = tag_of(&j);
                Ok(if key.0 == Kind::Predicate {
                    let c = Cond::read(&t)?;
                    c.refs(&mut refs);
                    Entry::Cond(c)
                } else {
                    let n = Num::read(&t, key.0)?;
                    n.refs(key.0, &mut refs);
                    Entry::Num(n)
                })
            });
            match read {
                Ok(e) => {
                    wait.insert(key, (e, refs));
                }
                Err(e) => bad(&key, e),
            }
        }
        // 引用的都载入了才载入；转不动时剩下的就是缺东西的和绕回自己的
        let mut all = Self::default();
        loop {
            let ready: Vec<_> = wait.iter().filter(|(_, (_, refs))| refs.iter().all(|(k, id)| all.has(*k, id))).map(|(k, _)| k.clone()).collect();
            if ready.is_empty() {
                break;
            }
            for key in ready {
                match wait.remove(&key).map(|e| e.0) {
                    Some(Entry::Num(n)) => all.table(key.0).insert(key.1, n),
                    Some(Entry::Cond(c)) => {
                        all.predicate.insert(key.1, c);
                        None
                    }
                    None => None,
                };
            }
        }
        for (key, (_, refs)) in &wait {
            let lost: Vec<&str> = refs.iter().filter(|(k, id)| !all.has(*k, id)).map(|r| r.1.as_str()).collect();
            bad(key, format!("引用的 {} 没有，或者绕回了自己", lost.join("、")));
        }
        all
    }

    fn table(&mut self, kind: Kind) -> &mut BTreeMap<String, Num> {
        if kind == Kind::Float { &mut self.float } else { &mut self.int }
    }

    pub fn get(&self, kind: Kind, id: &str) -> Option<&Num> {
        if kind == Kind::Float { self.float.get(id) } else { self.int.get(id) }
    }

    pub fn predicate(&self, id: &str) -> Option<&Cond> {
        self.predicate.get(id)
    }

    fn has(&self, kind: Kind, id: &str) -> bool {
        if kind == Kind::Predicate { self.predicate.contains_key(id) } else { self.get(kind, id).is_some() }
    }

    pub fn names(&self, kind: Kind) -> Vec<&str> {
        match kind {
            Kind::Predicate => self.predicate.keys().map(String::as_str).collect(),
            Kind::Float => self.float.keys().map(String::as_str).collect(),
            Kind::Int => self.int.keys().map(String::as_str).collect(),
        }
    }

    /// 直接写的内容里引用的名字都有没有；缺的那个。
    pub fn missing(&self, n: &Num, kind: Kind) -> Option<(Kind, String)> {
        let mut refs = BTreeSet::new();
        n.refs(kind, &mut refs);
        refs.into_iter().find(|(k, id)| !self.has(*k, id))
    }
}

// ---------------- 算 ----------------

const OVERFLOW: &str = "integer overflow";
const ZERO: &str = "/ by zero";

/// `ContextIntProvider.longToIntSafe`
fn narrow(v: i64) -> Val<i32> {
    i32::try_from(v).map_err(|_| format!("Value {v} can't be safely converted to int"))
}

/// `Mth.SIN`：一圈 65536 格的表。
fn sin_at(i: f64) -> f32 {
    let n = (i as i64) & 65535;
    (n as f64 / 10430.378350470453).sin() as f32
}

impl<'a> NumCtx<'a> {
    pub(super) fn bounded<T>(&mut self, run: impl FnOnce(&mut Self) -> Val<T>) -> Val<T> {
        let Some((work, depth)) = &mut self.budget else { return run(self) };
        if *depth >= 32 || *work == 0 {
            *work = 0;
            return Err("提供器嵌套或求值量超出上限".into());
        }
        *depth += 1;
        *work -= 1;
        let result = run(self);
        if let Some((work, depth)) = &mut self.budget {
            *depth -= 1;
            if *work == 0 { return Err("提供器求值量超出上限".into()) }
        }
        result
    }

    fn num(&self, r: &'a R, kind: Kind) -> Val<&'a Num> {
        match r {
            Ref::Inline(n) => Ok(n),
            // 载入时、解析时都查过
            Ref::Name(id) => self.book.numbers.get(kind, id).ok_or_else(|| format!("没有 {id}")),
        }
    }

    fn next(&mut self) -> u64 {
        super::cmd::random::next(&mut self.random)
    }

    /// 0（含）～n（不含）。
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    /// `RandomSource.nextFloat`：24 位。
    pub fn next_float(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1 << 24) as f32
    }

    /// `getFloatUnsafe`；不是有限数也照样给出来。
    pub fn float_ref(&mut self, r: &'a R) -> Val<f32> {
        let n = self.num(r, Kind::Float)?;
        self.float(n)
    }

    /// `getIntUnsafe`
    pub fn int_ref(&mut self, r: &'a R) -> Val<i32> {
        let n = self.num(r, Kind::Int)?;
        self.int(n)
    }

    /// `getFloat`：算不出来是 0。
    pub fn float_or_zero(&mut self, r: &'a R) -> f32 {
        self.float_ref(r).ok().filter(|v| v.is_finite()).unwrap_or(0.0)
    }

    /// `getInt`
    pub fn int_or_zero(&mut self, r: &'a R) -> i32 {
        self.int_ref(r).unwrap_or(0)
    }

    pub fn holder(&self, w: Who) -> Option<&str> {
        match w {
            Who::This => self.this.as_deref(),
            Who::Target => self.target.as_deref(),
            Who::Other => None,
        }
    }

    /// `StoredNumberAccess.getNumericTag`
    fn stored(&self, id: &str, path: &NbtPath) -> Option<Tag> {
        let mut v = path.get(self.storage.get(id)?).ok()?;
        (v.len() == 1).then(|| v.remove(0)).filter(|t| t.as_f64().is_some())
    }

    /// 抽一个、选一个；都没选上是 None。
    fn pick(&mut self, n: &'a Num) -> Option<&'a R> {
        match n {
            Num::Weighted(l) => {
                let mut at = self.below(l.iter().map(|e| e.0 as u64).sum());
                l.iter()
                    .find(|(w, _)| {
                        let hit = at < *w as u64;
                        at = at.saturating_sub(*w as u64);
                        hit
                    })
                    .map(|e| &e.1)
            }
            Num::Pick(cases, rest) => {
                for (c, r) in cases {
                    if self.test_ref(c) {
                        return Some(r);
                    }
                }
                rest.as_ref()
            }
            _ => None,
        }
    }

    pub fn float(&mut self, n: &'a Num) -> Val<f32> {
        self.bounded(|cx| cx.eval_float(n))
    }

    fn eval_float(&mut self, n: &'a Num) -> Val<f32> {
        Ok(match n {
            Num::Float(v) => *v,
            Num::Int(v) => *v as f32,
            Num::Un(op, a) => {
                let v = self.float_ref(a)?;
                match op {
                    Un::Abs => v.abs(),
                    Un::Negate => -v,
                    Un::Floor => v.floor(),
                    // `Mth.ceil`、`Math.round` 先变成 int
                    Un::Ceil => v.ceil() as i32 as f32,
                    Un::Round => (v as f64 + 0.5).floor() as i32 as f32,
                    Un::Truncate => v.trunc(),
                    Un::Sqrt => v.sqrt(),
                    Un::Sin => sin_at(v as f64 * 10430.378350470453),
                    Un::Cos => sin_at(v as f64 * 10430.378350470453 + 16384.0),
                }
            }
            Num::Bin(op, a, b) => {
                if *op == Bin::Mod {
                    // 先算右边
                    let r = self.float_ref(b)?;
                    return if r == 0.0 { Ok(f32::NAN) } else { Ok(self.float_ref(a)? % r) };
                }
                let (l, r) = (self.float_ref(a)?, self.float_ref(b)?);
                match op {
                    Bin::Sub => l - r,
                    Bin::Div => l / r,
                    Bin::Pow if l == 0.0 && r == 0.0 => f32::NAN,
                    Bin::Pow => java_pow(l as f64, r as f64) as f32,
                    Bin::Mod | Bin::FloorMod | Bin::FloorDiv => return Err("浮点没有这种运算".into()),
                }
            }
            Num::Agg(op, l) => {
                let mut out = match op {
                    Agg::Max => -f32::MAX,
                    Agg::Min => f32::MAX,
                    Agg::Mul => 1.0,
                    Agg::Avg | Agg::Length | Agg::Add => 0.0,
                };
                for r in l {
                    let v = self.float_ref(r)?;
                    out = match op {
                        Agg::Avg | Agg::Add => out + v,
                        Agg::Length => out + v * v,
                        Agg::Mul => out * v,
                        // `Math.max`、`Math.min`：有 NaN 就是 NaN
                        _ if v.is_nan() || out.is_nan() => f32::NAN,
                        Agg::Max => out.max(v),
                        Agg::Min => out.min(v),
                    };
                }
                match op {
                    Agg::Avg => out / l.len() as f32,
                    Agg::Length => out.sqrt(),
                    _ => out,
                }
            }
            Num::Convert(a) => self.int_ref(a)? as f32,
            Num::Uniform(a, b) => {
                let (min, max) = (self.float_ref(a)?, self.float_ref(b)?);
                if min >= max { min } else { self.next_float() * (max - min) + min }
            }
            Num::Weighted(_) | Num::Pick(..) => match self.pick(n) {
                Some(r) => self.float_ref(r)?,
                None => 0.0,
            },
            Num::Storage { id, path, fallback } => match (self.stored(id, path).and_then(|t| t.as_f64()), fallback) {
                (Some(v), _) => v as f32,
                (None, Some(r)) => self.float_ref(r)?,
                (None, None) => 0.0,
            },
            Num::Level(v) => v.ok_or("附魔等级是 0，表里没有")?,
            Num::Attribute(id) => return Err(format!("引擎还没有维度属性 {id}")),
            Num::Score { .. } | Num::Binomial(..) => return Err("浮点没有这种提供器".into()),
        })
    }

    pub fn int(&mut self, n: &'a Num) -> Val<i32> {
        self.bounded(|cx| cx.eval_int(n))
    }

    fn eval_int(&mut self, n: &'a Num) -> Val<i32> {
        let exact = |v: Option<i32>| v.ok_or_else(|| OVERFLOW.to_string());
        Ok(match n {
            Num::Int(v) => *v,
            Num::Float(v) => *v as i32,
            Num::Un(op, a) => {
                let v = self.int_ref(a)?;
                match op {
                    Un::Abs => v.checked_abs().ok_or("Overflow to represent absolute value of Integer.MIN_VALUE")?,
                    Un::Negate => exact(v.checked_neg())?,
                    _ => return Err("整数没有这种运算".into()),
                }
            }
            Num::Bin(op, a, b) => {
                let (l, r) = (self.int_ref(a)?, self.int_ref(b)?);
                if r == 0 && !matches!(op, Bin::Sub | Bin::Pow) {
                    return Err(ZERO.into());
                }
                match op {
                    Bin::Sub => exact(l.checked_sub(r))?,
                    // Java 的 / 和 %：最小的数除以 −1 绕回来
                    Bin::Div => l.wrapping_div(r),
                    Bin::Mod => l.wrapping_rem(r),
                    Bin::FloorMod => l.wrapping_rem(r).wrapping_add(if l.wrapping_rem(r) != 0 && (l ^ r) < 0 { r } else { 0 }),
                    // `Math.floorDivExact`
                    Bin::FloorDiv => exact(l.checked_div(r))? - (l.wrapping_rem(r) != 0 && (l ^ r) < 0) as i32,
                    Bin::Pow if l == 0 && r == 0 => return Err("Result of 0 to the power of 0 is undefined".into()),
                    Bin::Pow if r < 0 => return Err("negative exponent".into()),
                    Bin::Pow => exact(l.checked_pow(r as u32))?,
                }
            }
            Num::Agg(op, l) => {
                let mut out: i64 = match op {
                    Agg::Max => i32::MIN as i64,
                    Agg::Min => i32::MAX as i64,
                    Agg::Mul => 1,
                    Agg::Avg | Agg::Length | Agg::Add => 0,
                };
                for r in l {
                    let v = self.int_ref(r)? as i64;
                    out = match op {
                        Agg::Avg | Agg::Add => out.wrapping_add(v),
                        Agg::Mul => out.wrapping_mul(v),
                        Agg::Max => out.max(v),
                        Agg::Min => out.min(v),
                        Agg::Length => return Err("整数没有这种运算".into()),
                    };
                }
                narrow(if *op == Agg::Avg { out / l.len() as i64 } else { out })?
            }
            Num::Convert(a) => {
                // `floatToIntSafe`
                let v = self.float_ref(a)?;
                if !v.is_finite() {
                    return Err(format!("Value {} can't be safely converted to int", float_text(v)));
                }
                narrow(v as i64)?
            }
            Num::Uniform(a, b) => {
                let (min, max) = (self.int_ref(a)?, self.int_ref(b)?);
                if min >= max { min } else { (min as i64 + self.below((max as i64 - min as i64 + 1) as u64) as i64) as i32 }
            }
            Num::Weighted(_) | Num::Pick(..) => match self.pick(n) {
                Some(r) => self.int_ref(r)?,
                None => 0,
            },
            Num::Storage { id, path, fallback } => match (self.stored(id, path).as_ref().and_then(int_value), fallback) {
                (Some(v), _) => v,
                (None, Some(r)) => self.int_ref(r)?,
                (None, None) => 0,
            },
            Num::Score { target, objective, fallback } => {
                let who = match target {
                    Target::Fixed(n) => Some(n.as_str()),
                    Target::Context(w) => self.holder(*w),
                };
                match (who.and_then(|w| self.scoreboard.get(w, objective)), fallback) {
                    (Some(v), _) => v,
                    (None, Some(r)) => self.int_ref(r)?,
                    (None, None) => 0,
                }
            }
            Num::Binomial(n, p) => {
                let (n, p) = (self.int_ref(n)?, self.float_ref(p)?);
                if !p.is_finite() {
                    return Err(format!("Invalid value: {}", float_text(p)));
                }
                if let Some((work, _)) = &mut self.budget {
                    *work = work.saturating_sub(n.max(0) as u32);
                    if *work == 0 { return Err("二项分布次数超出求值上限".into()) }
                }
                (0..n).filter(|_| self.next_float() < p).count() as i32
            }
            Num::Attribute(id) => return Err(format!("引擎还没有维度属性 {id}")),
            Num::Level(_) => return Err("整数没有这种提供器".into()),
        })
    }
}

/// `Math.pow`：底数是 ±1、指数是无穷或 NaN 时 Java 给 NaN，C 给 1。
fn java_pow(a: f64, b: f64) -> f64 {
    if b.is_nan() || (a.abs() == 1.0 && b.is_infinite()) { f64::NAN } else { a.powf(b) }
}

/// `Float.toString`
pub(crate) fn float_text(v: f32) -> String {
    if v.is_nan() {
        "NaN".into()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        super::nbt::java_float(v)
    }
}
