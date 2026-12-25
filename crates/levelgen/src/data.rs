//! 读官方 jar 里 `data/minecraft/worldgen/` 的 json。字段照原版 26.3 各类的 `CODEC`。
//!
//! 打开时只读出文件和解析 json 语法；用到哪个函数才解析成密度函数、规则，引用跟着解析。

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::biome::Biome;
use crate::density::{BinaryOp, DensityFunction, Function, Metric, RoundOp, ShiftKind, Simple, Spline, Tiling, UnaryOp};
use crate::material::{Anchor, MaterialCondition, MaterialRule};
use crate::noise::{BlendedNoise, Normalization, NormalNoise};
use crate::settings::{NoiseGeneratorSettings, NoiseRouter};
use crate::{BiomeKey, BlockState, Error};

const ROOT: &str = "data/minecraft/worldgen/";
const FOLDERS: [&str; 6] = ["noise/", "density_function/", "noise_settings/", "material_rule/", "material_condition/", "biome/"];

pub(crate) type NoiseParameters = Arc<HashMap<String, Arc<NormalNoise>>>;

pub struct WorldgenData {
    /// 键是相对 [`ROOT`] 的路径。
    files: BTreeMap<String, Value>,
    loaded: Mutex<Loaded>,
}

#[derive(Default)]
struct Loaded {
    noises: Option<NoiseParameters>,
    functions: HashMap<String, Function>,
    rules: HashMap<String, Arc<MaterialRule>>,
    conditions: HashMap<String, Arc<MaterialCondition>>,
    /// 正在解析的文件，查引用成环。
    open: Vec<String>,
}

/// 补上默认的命名空间。
pub(crate) fn full_name(name: &str) -> String {
    if name.contains(':') { name.into() } else { format!("minecraft:{name}") }
}

impl WorldgenData {
    pub fn open(jar: &Path) -> Result<Self, Error> {
        let fail = |e: &dyn std::fmt::Display| Error(format!("读不了 {}：{e}", jar.display()));
        // 先整个读进内存，只打开要的条目：在磁盘上一个个跳着读慢得多
        let jar_bytes = std::fs::read(jar).map_err(|e| fail(&e))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(jar_bytes)).map_err(|e| fail(&e))?;
        let mut files = Vec::new();
        let wanted = |path: &str| path.ends_with(".json") && FOLDERS.iter().any(|f| path.starts_with(f));
        let names: Vec<String> = zip.file_names().filter(|n| n.strip_prefix(ROOT).is_some_and(wanted)).map(str::to_owned).collect();
        for name in names {
            let mut text = String::new();
            zip.by_name(&name).map_err(|e| fail(&e))?.read_to_string(&mut text).map_err(|e| fail(&e))?;
            files.push((name[ROOT.len()..].to_owned(), text));
        }
        if files.is_empty() {
            return Err(fail(&format!("里面没有 {ROOT}")));
        }
        Self::from_files(files.iter().map(|(p, t)| (p.as_str(), t.as_str())))
    }

    /// 不经过 jar，直接给文件：（相对 `data/minecraft/worldgen/` 的路径，json 文本）。
    pub fn from_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Result<Self, Error> {
        let parse = |(path, text): (&str, &str)| match serde_json::from_str(text) {
            Ok(v) => Ok((path.to_owned(), v)),
            Err(e) => Err(Error(format!("{path} 不是有效的 json：{e}"))),
        };
        Ok(Self { files: files.into_iter().map(parse).collect::<Result<_, _>>()?, loaded: Mutex::default() })
    }

    /// 一个文件夹里全部条目的名字，排好序。
    fn names(&self, folder: &str) -> impl Iterator<Item = (String, &str)> {
        self.files.keys().filter_map(move |p| Some((format!("minecraft:{}", p.strip_prefix(folder)?.strip_suffix(".json")?), p.as_str())))
    }

    pub fn noise_names(&self) -> Vec<String> {
        self.names("noise/").map(|(n, _)| n).collect()
    }

    pub(crate) fn noises(&self) -> Result<NoiseParameters, Error> {
        self.loader().noises()
    }

    pub fn density_function(&self, name: &str) -> Result<Arc<DensityFunction>, Error> {
        self.loader().function(name, "")
    }

    pub fn material_rule(&self, name: &str) -> Result<Arc<MaterialRule>, Error> {
        self.loader().rule(name, "")
    }

    pub fn noise_settings(&self, name: &str) -> Result<NoiseGeneratorSettings, Error> {
        let path = path_of("noise_settings/", name);
        let node = self.node(&path, "")?;
        let mut loader = self.loader();
        let noise = node.field("noise")?;
        let (min_y, height) = (noise.field("min_y")?.int()?, noise.field("height")?.int()?);
        if min_y % 16 != 0 || height % 16 != 0 || height <= 0 || !(-2032..=2031).contains(&min_y) || min_y + height > 2032 {
            return Err(node.error(format!("高度范围不对：min_y {min_y}，height {height}")));
        }
        let router = node.field("noise_router")?;
        let functions = NoiseRouter::NAMES.iter().map(|n| loader.parse_function(router.field(n)?)).collect::<Result<Vec<_>, _>>()?;
        let mut spawn_target = Vec::new();
        for point in node.field("spawn_target")?.list()? {
            let mut parameters = Vec::new();
            for (name, range) in point.value.as_object().ok_or_else(|| point.wrong("对象"))? {
                // 单独一个数是两头一样的范围
                let range = match range.as_array().map(|r| &r[..]) {
                    Some([min, max]) => [node.with(min).float()?, node.with(max).float()?],
                    _ => [node.with(range).float()?; 2],
                };
                parameters.push((loader.function(name, node.path)?, range.map(crate::climate::quantize)));
            }
            spawn_target.push(crate::SpawnTargetPoint { parameters });
        }
        Ok(NoiseGeneratorSettings {
            spawn_target,
            min_y,
            height,
            sea_level: node.field("sea_level")?.int()?,
            default_block: node.field("default_block")?.block()?,
            default_fluid: node.field("default_fluid")?.block()?,
            noise_router: NoiseRouter::new(functions.try_into().unwrap()),
            material_rule: loader.parse_rule(node.field("material_rule")?)?,
            legacy_random_source: node.field("legacy_random_source")?.bool()?,
        })
    }

    pub fn biome(&self, name: &str) -> Result<Biome, Error> {
        let path = path_of("biome/", name);
        let node = self.node(&path, "")?;
        let frozen = match node.get("temperature_modifier").map(|n| n.str()).transpose()? {
            None | Some("none") => false,
            Some("frozen") => true,
            Some(other) => return Err(node.error(format!("不认识的 temperature_modifier {other}"))),
        };
        Ok(Biome { temperature: node.field("temperature")?.float()?, frozen })
    }

    fn node<'a>(&'a self, path: &'a str, from: &str) -> Result<Node<'a>, Error> {
        match self.files.get(path) {
            Some(value) => Ok(Node { value, path }),
            None if from.is_empty() => Err(Error(format!("没有 {path}"))),
            None => Err(Error(format!("{from}：引用的 {path} 不存在"))),
        }
    }

    fn loader(&self) -> Loader<'_> {
        // 上次解析中途出错会留下打开着的文件
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        loaded.open.clear();
        Loader { data: self, loaded }
    }
}

fn path_of(folder: &str, name: &str) -> String {
    format!("{folder}{}.json", name.strip_prefix("minecraft:").unwrap_or(name))
}

/// json 里的一个值，带着所在的文件，报错用。
#[derive(Clone, Copy)]
struct Node<'a> {
    value: &'a Value,
    path: &'a str,
}

impl<'a> Node<'a> {
    fn error(&self, message: impl std::fmt::Display) -> Error {
        Error(format!("{}：{message}", self.path))
    }

    fn with(&self, value: &'a Value) -> Self {
        Self { value, path: self.path }
    }

    fn get(&self, name: &str) -> Option<Self> {
        self.value.get(name).map(|v| self.with(v))
    }

    fn field(&self, name: &str) -> Result<Self, Error> {
        self.get(name).ok_or_else(|| self.error(format!("缺字段 {name}")))
    }

    fn list(&self) -> Result<impl Iterator<Item = Self> + use<'a>, Error> {
        let (list, node) = (self.value.as_array().ok_or_else(|| self.wrong("数组"))?, *self);
        Ok(list.iter().map(move |v| node.with(v)))
    }

    fn wrong(&self, want: &str) -> Error {
        self.error(format!("应该是{want}：{}", self.value.to_string().chars().take(80).collect::<String>()))
    }

    fn str(&self) -> Result<&'a str, Error> {
        self.value.as_str().ok_or_else(|| self.wrong("字符串"))
    }

    fn bool(&self) -> Result<bool, Error> {
        self.value.as_bool().ok_or_else(|| self.wrong("真假值"))
    }

    fn double(&self) -> Result<f64, Error> {
        self.value.as_f64().ok_or_else(|| self.wrong("数字"))
    }

    fn float(&self) -> Result<f32, Error> {
        Ok(self.double()? as f32)
    }

    /// 密度函数里的常量，原版限制在正负一百万以内。
    fn noise_value(&self) -> Result<f32, Error> {
        let v = self.float()?;
        if v.abs() <= 1_000_000.0 { Ok(v) } else { Err(self.wrong("正负一百万以内的数")) }
    }

    fn int(&self) -> Result<i32, Error> {
        let whole = self.value.as_i64().or_else(|| self.value.as_f64().filter(|v| v.fract() == 0.0).map(|v| v as i64));
        whole.and_then(|v| i32::try_from(v).ok()).ok_or_else(|| self.wrong("整数"))
    }

    fn positive(&self) -> Result<i32, Error> {
        self.int().ok().filter(|v| *v > 0).ok_or_else(|| self.wrong("正整数"))
    }

    fn axis(&self) -> Result<usize, Error> {
        ["x", "y", "z"].iter().position(|a| self.value == a).ok_or_else(|| self.wrong("轴 x、y、z"))
    }

    fn kind(&self) -> Result<&'a str, Error> {
        let kind = self.field("type")?.str()?;
        Ok(kind.strip_prefix("minecraft:").unwrap_or(kind))
    }

    fn unknown(&self, what: &str) -> Error {
        self.error(format!("不认识的{what}类型 {}", self.value["type"].as_str().unwrap_or("?")))
    }

    fn block(&self) -> Result<BlockState, Error> {
        if let Some(name) = self.value.as_str() {
            return Ok(BlockState::of(&full_name(name)));
        }
        let name = full_name(self.field("id")?.str()?);
        let Some(properties) = self.get("properties") else { return Ok(BlockState::of(&name)) };
        let properties = properties.value.as_object().ok_or_else(|| properties.wrong("对象"))?;
        let pairs = properties.iter().map(|(k, v)| Ok(format!("{k}={}", self.with(v).str()?))).collect::<Result<Vec<_>, Error>>()?;
        Ok(BlockState::of(&if pairs.is_empty() { name } else { format!("{name}[{}]", pairs.join(",")) }))
    }

    fn anchor(&self) -> Result<Anchor, Error> {
        type Make = fn(i32) -> Anchor;
        let kinds: [(&str, Make); 4] = [
            ("absolute", Anchor::Absolute),
            ("above_bottom", Anchor::AboveBottom),
            ("below_top", Anchor::BelowTop),
            ("relative_to_sea_level", Anchor::RelativeToSeaLevel),
        ];
        let mut found = kinds.iter().filter_map(|(name, make)| Some((self.get(name)?, make)));
        match (found.next(), found.next()) {
            (Some((v, make)), None) => Ok(make(v.int()?)),
            _ => Err(self.wrong("高度（absolute、above_bottom、below_top、relative_to_sea_level 之一）")),
        }
    }
}

struct Loader<'a> {
    data: &'a WorldgenData,
    loaded: std::sync::MutexGuard<'a, Loaded>,
}

impl<'a> Loader<'a> {
    /// 解析被引用的文件；`known`、`store` 是对应的表。
    fn reference<T: Clone>(
        &mut self,
        folder: &str,
        name: &str,
        from: &str,
        table: fn(&mut Loaded) -> &mut HashMap<String, T>,
        parse: fn(&mut Self, Node) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let path = path_of(folder, name);
        if let Some(known) = table(&mut self.loaded).get(&path) {
            return Ok(known.clone());
        }
        if let Some(i) = self.loaded.open.iter().position(|p| *p == path) {
            let cycle = self.loaded.open[i..].join(" → ");
            return Err(Error(format!("引用成环：{cycle} → {path}")));
        }
        let data = self.data;
        let node = data.node(&path, from)?;
        self.loaded.open.push(path.clone());
        let value = parse(self, node)?;
        self.loaded.open.pop();
        table(&mut self.loaded).insert(path, value.clone());
        Ok(value)
    }

    fn function(&mut self, name: &str, from: &str) -> Result<Function, Error> {
        self.reference("density_function/", name, from, |l| &mut l.functions, Self::parse_function)
    }

    fn rule(&mut self, name: &str, from: &str) -> Result<Arc<MaterialRule>, Error> {
        self.reference("material_rule/", name, from, |l| &mut l.rules, Self::parse_rule)
    }

    fn condition(&mut self, name: &str, from: &str) -> Result<Arc<MaterialCondition>, Error> {
        self.reference("material_condition/", name, from, |l| &mut l.conditions, Self::parse_condition)
    }

    fn noises(&mut self) -> Result<NoiseParameters, Error> {
        if let Some(n) = &self.loaded.noises {
            return Ok(n.clone());
        }
        let mut noises = HashMap::new();
        for (name, path) in self.data.names("noise/") {
            let node = self.data.node(path, "")?;
            let optional = |field: &str, default: f64| node.get(field).map_or(Ok(default), |n| n.double());
            let octave_count = node.get("octave_count").map_or(Ok(1), |n| n.positive())?;
            let amplitude_modifiers = match node.get("amplitude_modifiers") {
                Some(list) => list.list()?.map(|n| n.double()).collect::<Result<Vec<_>, _>>()?,
                None => Vec::new(),
            };
            let normalize = match node.get("normalize").map(|n| n.value) {
                None | Some(Value::Bool(true)) => Normalization::Enabled,
                Some(Value::Bool(false)) => Normalization::Disabled,
                Some(Value::String(s)) if s == "legacy" => Normalization::Legacy,
                _ => return Err(node.error("normalize 应该是 true、false 或 \"legacy\"")),
            };
            let noise = NormalNoise {
                name: name.clone(),
                base_amplitude: optional("base_amplitude", 1.0)?,
                base_octave: node.field("base_octave")?.int()?,
                octave_count,
                normalize,
                amplitude_modifiers,
            };
            noises.insert(name, Arc::new(noise));
        }
        Ok(self.loaded.noises.insert(Arc::new(noises)).clone())
    }

    fn noise(&mut self, node: Node) -> Result<Arc<NormalNoise>, Error> {
        let name = full_name(node.str()?);
        self.noises()?.get(&name).cloned().ok_or_else(|| node.error(format!("没有噪声 {name}")))
    }

    fn parse_function(&mut self, node: Node) -> Result<Function, Error> {
        match node.value {
            Value::Number(_) => return Ok(Arc::new(DensityFunction::Constant(node.noise_value()?))),
            Value::String(name) => {
                let function = self.function(name, node.path)?;
                return Ok(Arc::new(DensityFunction::Reference { name: full_name(name).into(), function }));
            }
            _ => {}
        }
        use DensityFunction as F;
        let kind = node.kind()?;
        let mut child = |name: &str| self.parse_function(node.field(name)?);
        let function = match kind {
            "constant" => F::Constant(node.field("value")?.noise_value()?),
            "blend_alpha" => F::Simple(Simple::BlendAlpha),
            "blend_offset" => F::Simple(Simple::BlendOffset),
            "beardifier" => F::Simple(Simple::Beardifier),
            "noise" => {
                let mut shift = |name: &str| node.get(name).map_or_else(|| Ok(Arc::new(F::Constant(0.0))), |n| self.parse_function(n));
                let shift = [shift("shift_x")?, shift("shift_y")?, shift("shift_z")?];
                let noise = self.noise(node.field("noise")?)?;
                F::Noise { noise, xz_scale: node.field("xz_scale")?.double()?, y_scale: node.field("y_scale")?.double()?, shift }
            }
            "shift_a" => F::Shift(ShiftKind::A, self.noise(node.field("noise")?)?),
            "shift_b" => F::Shift(ShiftKind::B, self.noise(node.field("noise")?)?),
            "shift" => F::Shift(ShiftKind::Xyz, self.noise(node.field("noise")?)?),
            "end_outer_islands" => F::EndOuterIslands,
            "distance_to_point" => {
                let point = node.field("point")?;
                let list = point.list()?.map(|n| n.int()).collect::<Result<Vec<_>, _>>()?;
                let metric = node.field("metric")?;
                let metric = match metric.str()? {
                    "euclidean" => Metric::Euclidean,
                    "euclidean_squared" => Metric::EuclideanSquared,
                    "manhattan" => Metric::Manhattan,
                    "chebyshev" => Metric::Chebyshev,
                    _ => return Err(metric.wrong("认识的距离算法")),
                };
                F::DistanceToPoint { point: list.try_into().map_err(|_| point.wrong("三个整数"))?, metric }
            }
            "gradient" => {
                let tiling = match node.get("tiling").map(|n| n.str()).transpose()? {
                    None | Some("clamp_to_edge") => Tiling::Clamp,
                    Some("repeat") => Tiling::Repeat,
                    Some("mirrored_repeat") => Tiling::MirroredRepeat,
                    Some(other) => return Err(node.error(format!("不认识的 tiling {other}"))),
                };
                let (from, to) = (node.field("from_coordinate")?.int()?, node.field("to_coordinate")?.int()?);
                if from == to {
                    return Err(node.error("from_coordinate 和 to_coordinate 不能相等"));
                }
                let (from_value, to_value) = (node.field("from_value")?.noise_value()?, node.field("to_value")?.noise_value()?);
                F::Gradient { axis: node.field("axis")?.axis()?, tiling, from, to, from_value, to_value }
            }
            "old_blended_noise" => {
                let number = |name: &str| node.field(name)?.double();
                F::OldBlendedNoise(BlendedNoise {
                    xz_scale: number("xz_scale")?,
                    y_scale: number("y_scale")?,
                    xz_factor: number("xz_factor")?,
                    y_factor: number("y_factor")?,
                    smear_scale_multiplier: number("smear_scale_multiplier")?,
                })
            }
            "abs" => F::Unary(UnaryOp::Abs, child("input")?),
            "square" => F::Unary(UnaryOp::Square, child("input")?),
            "cube" => F::Unary(UnaryOp::Cube, child("input")?),
            "sqrt" => F::Unary(UnaryOp::Sqrt, child("input")?),
            "half_negative" => F::Unary(UnaryOp::HalfNegative, child("input")?),
            "quarter_negative" => F::Unary(UnaryOp::QuarterNegative, child("input")?),
            "reciprocal" => F::Unary(UnaryOp::Reciprocal, child("input")?),
            "negate" => F::Unary(UnaryOp::Negate, child("input")?),
            "squeeze" => F::Unary(UnaryOp::Squeeze, child("input")?),
            "log" => F::Unary(UnaryOp::Log, child("input")?),
            "sign" => F::Unary(UnaryOp::Sign, child("input")?),
            "floor" | "round" | "ceil" | "truncate" => {
                let op = match kind {
                    "floor" => RoundOp::Floor,
                    "round" => RoundOp::Round,
                    "ceil" => RoundOp::Ceil,
                    _ => RoundOp::Truncate,
                };
                let input = child("input")?;
                let multiple = if node.get("multiple").is_some() { child("multiple")? } else { Arc::new(F::Constant(1.0)) };
                F::Round { op, input, multiple }
            }
            "add" => F::Binary(BinaryOp::Add, child("left")?, child("right")?),
            "sub" => F::Binary(BinaryOp::Sub, child("left")?, child("right")?),
            "mul" => F::Binary(BinaryOp::Mul, child("left")?, child("right")?),
            "div" => F::Binary(BinaryOp::Div, child("left")?, child("right")?),
            "min" => F::Binary(BinaryOp::Min, child("left")?, child("right")?),
            "max" => F::Binary(BinaryOp::Max, child("left")?, child("right")?),
            "pow" => F::Pow(child("base")?, child("exponent")?),
            "spline" => F::Spline(self.parse_spline(node.field("spline")?)?),
            "lerp" => F::Lerp { alpha: child("alpha")?, first: child("first")?, second: child("second")? },
            "clamp" => {
                let (min, max) = (node.field("min")?.noise_value()?, node.field("max")?.noise_value()?);
                if max < min {
                    return Err(node.error(format!("clamp 的 min {min} 大于 max {max}")));
                }
                F::Clamp { input: child("input")?, min, max }
            }
            "range_choice" => F::RangeChoice {
                input: child("input")?,
                min: node.field("min_inclusive")?.noise_value()?,
                max: node.field("max_exclusive")?.noise_value()?,
                inside: child("when_in_range")?,
                outside: child("when_out_of_range")?,
            },
            "interval_select" => {
                let input = child("input")?;
                let thresholds = node.field("thresholds")?.list()?.map(|n| n.noise_value()).collect::<Result<Vec<_>, _>>()?;
                let functions = node.field("functions")?.list()?.map(|n| self.parse_function(n)).collect::<Result<Vec<_>, _>>()?;
                if functions.len() < 2 || thresholds.len() + 1 != functions.len() || !thresholds.is_sorted() {
                    return Err(node.error("interval_select 的 thresholds 要从小到大，并且比 functions 少一个"));
                }
                F::IntervalSelect { input, thresholds, functions }
            }
            "cache" => F::Cache(child("input")?),
            "blend_density" => F::BlendDensity(child("input")?),
            "interpolated" => {
                F::Interpolated { input: child("input")?, cell_xz: node.field("cell_size_xz")?.positive()?, cell_y: node.field("cell_size_y")?.positive()? }
            }
            "slice" => F::Slice { axis: node.field("axis")?.axis()?, at: node.field("coordinate")?.int()?, input: child("input")? },
            "find_top_surface" => F::FindTopSurface {
                density: child("density")?,
                upper_bound: child("upper_bound")?,
                lower_bound: node.field("lower_bound")?.int()?,
                cell_height: node.field("cell_height")?.positive()?,
            },
            _ => return Err(node.unknown("密度函数")),
        };
        Ok(Arc::new(function))
    }

    fn parse_spline(&mut self, node: Node) -> Result<Spline, Error> {
        if node.value.is_number() {
            return Ok(Spline::Constant(node.float()?));
        }
        let coordinate = self.parse_function(node.field("coordinate")?)?;
        let (mut locations, mut values, mut derivatives) = (Vec::new(), Vec::new(), Vec::new());
        for point in node.field("points")?.list()? {
            locations.push(point.field("location")?.float()?);
            values.push(self.parse_spline(point.field("value")?)?);
            derivatives.push(point.field("derivative")?.float()?);
        }
        if values.is_empty() {
            return Err(node.error("样条一个点都没有"));
        }
        Ok(Spline::Multipoint { coordinate, locations: locations.into(), values, derivatives: derivatives.into() })
    }

    fn parse_rule(&mut self, node: Node) -> Result<Arc<MaterialRule>, Error> {
        if let Some(name) = node.value.as_str() {
            return self.rule(name, node.path);
        }
        Ok(Arc::new(match node.kind()? {
            "block" => MaterialRule::Block(node.field("result_state")?.block()?),
            "bandlands" => MaterialRule::Bandlands,
            "sequence" => MaterialRule::Sequence(node.field("sequence")?.list()?.map(|n| self.parse_rule(n)).collect::<Result<_, _>>()?),
            "condition" => MaterialRule::Condition(self.parse_condition(node.field("if_true")?)?, self.parse_rule(node.field("then_run")?)?),
            "ore_vein" => {
                // 还不做，但里面写的东西照样要读得进来
                for name in ["density", "richness", "filler_gap"] {
                    self.parse_function(node.field(name)?)?;
                }
                MaterialRule::OreVein
            }
            _ => return Err(node.unknown("地表规则")),
        }))
    }

    fn parse_condition(&mut self, node: Node) -> Result<Arc<MaterialCondition>, Error> {
        if let Some(name) = node.value.as_str() {
            return self.condition(name, node.path);
        }
        let multiplier = |name: &str| {
            let n = node.field(name)?;
            n.int().ok().filter(|v| (-20..=20).contains(v)).ok_or_else(|| n.wrong("-20 到 20 的整数"))
        };
        Ok(Arc::new(match node.kind()? {
            "biome" => {
                let biomes = node.field("biome_is")?;
                let list = if biomes.value.is_array() { biomes.list()?.collect() } else { vec![biomes] };
                let key = |n: Node| match n.str()? {
                    tag if tag.starts_with('#') => Err(n.error(format!("biome_is 里的标签 {tag} 还不支持"))),
                    name => Ok(BiomeKey::of(&full_name(name))),
                };
                MaterialCondition::Biome(list.into_iter().map(key).collect::<Result<_, _>>()?)
            }
            "noise_threshold" => MaterialCondition::NoiseThreshold {
                noise: self.noise(node.field("noise")?)?.name.clone(),
                min: node.field("min_threshold")?.double()?,
                max: node.field("max_threshold")?.double()?,
                is_3d: node.get("is_3d").map_or(Ok(false), |n| n.bool())?,
            },
            "vertical_gradient" => MaterialCondition::VerticalGradient {
                random_name: node.field("random_name")?.str()?.to_owned(),
                true_at_and_below: node.field("true_at_and_below")?.anchor()?,
                false_at_and_above: node.field("false_at_and_above")?.anchor()?,
            },
            "y_above" => MaterialCondition::YAbove {
                anchor: node.field("anchor")?.anchor()?,
                surface_depth_multiplier: multiplier("surface_depth_multiplier")?,
                add_stone_depth: node.field("add_stone_depth")?.bool()?,
            },
            "water" => MaterialCondition::Water {
                offset: node.field("offset")?.int()?,
                surface_depth_multiplier: multiplier("surface_depth_multiplier")?,
                add_stone_depth: node.field("add_stone_depth")?.bool()?,
            },
            "stone_depth" => {
                let surface = node.field("surface_type")?;
                MaterialCondition::StoneDepth {
                    offset: node.field("offset")?.int()?,
                    add_surface_depth: node.field("add_surface_depth")?.bool()?,
                    secondary_depth_range: node.field("secondary_depth_range")?.int()?,
                    ceiling: match surface.str()? {
                        "ceiling" => true,
                        "floor" => false,
                        _ => return Err(surface.wrong("ceiling 或 floor")),
                    },
                }
            }
            "temperature" => MaterialCondition::Temperature,
            "steep" => MaterialCondition::Steep,
            "hole" => MaterialCondition::Hole,
            "above_preliminary_surface" => MaterialCondition::AbovePreliminarySurface,
            "not" => MaterialCondition::Not(self.parse_condition(node.field("invert")?)?),
            _ => return Err(node.unknown("地表规则条件")),
        }))
    }
}
