//! animation.json → 按骨头编号存好的关键帧（BakedAnimationsAdapter）。时间单位是刻（1/20 秒）。

use crate::ease::{Ease, spline};
use crate::model::Model;
use crate::molang::Expr;
use glam::Vec3;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loop {
    /// 照动画文件里写的。
    Default,
    Once,
    Hold,
    Loop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Sound,
    Particle,
    Custom,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub at: f64,
    pub what: What,
    pub text: Arc<str>,
}

#[derive(Clone, Debug)]
enum Val {
    Fixed(Vec3),
    Expr(Box<[Expr; 3]>),
}

#[derive(Debug)]
struct Key {
    /// 到第几刻为止、有多长。
    end: f64,
    len: f64,
    from: Val,
    to: Val,
    ease: Ease,
    arg: Option<f64>,
    /// 样条要的前后两点。
    around: Option<Box<[Val; 2]>>,
}

/// 一个通道（转、挪或缩放）的关键帧。
#[derive(Default, Debug)]
pub(crate) struct Keys {
    list: Vec<Key>,
    turn: bool,
}

#[derive(Debug)]
pub(crate) struct Track {
    pub bone: u16,
    pub rot: Keys,
    pub pos: Keys,
    pub scale: Keys,
}

#[derive(Debug)]
pub struct Anim {
    pub name: Arc<str>,
    pub len: f64,
    pub looped: Loop,
    pub(crate) tracks: Vec<Track>,
    pub events: Vec<Event>,
}

impl Anim {
    /// 某根骨头第 tick 刻的转动（弧度，x、y 照 GeckoLib 反过）、位移。没写的是 None。
    pub fn sample(&self, bone: u16, tick: f64) -> [Option<Vec3>; 2] {
        let t = self.tracks.iter().find(|t| t.bone == bone);
        let at = |k: &Keys| (!k.is_empty()).then(|| k.at(tick, None));
        t.map_or([None; 2], |t| [at(&t.rot), at(&t.pos)])
    }
}

impl Keys {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn val(&self, v: &Val, time: f64) -> Vec3 {
        match v {
            Val::Fixed(v) => *v,
            Val::Expr(e) => {
                let v = Vec3::from_array([0, 1, 2].map(|i| e[i].eval(time) as f32));
                if self.turn { radians(v) } else { v }
            }
        }
    }

    /// 第 tick 刻时这一段是：走了多少、哪一帧。
    fn find(&self, tick: f64) -> (f64, &Key) {
        let i = self.list.partition_point(|k| k.end <= tick);
        match self.list.get(i) {
            Some(k) => (tick - (k.end - k.len), k),
            None => (tick, self.list.last().unwrap()),
        }
    }

    /// 第 tick 刻的值。ease 有值时代替文件里写的缓动。
    pub fn at(&self, tick: f64, ease: Option<Ease>) -> Vec3 {
        let (at, k) = self.find(tick);
        let time = tick / 20.0;
        let b = self.val(&k.to, time);
        if at >= k.len {
            return b;
        }
        let a = self.val(&k.from, time);
        let t = at / k.len;
        let ease = ease.unwrap_or(k.ease);
        if let (Ease::SPLINE, Some(s)) = (ease, &k.around) {
            let (p, q) = (self.val(&s[0], time), self.val(&s[1], time));
            return Vec3::from_array([0, 1, 2].map(|i| spline(t, p[i] as f64, a[i] as f64, b[i] as f64, q[i] as f64) as f32));
        }
        a + (b - a) * ease.at(t, k.arg) as f32
    }

    /// 这一刻所在那一帧的起始值（不插值）。
    pub fn start(&self, tick: f64) -> Vec3 {
        self.val(&self.find(tick).1.from, tick / 20.0)
    }

    fn parse(v: &Value, turn: bool) -> Self {
        // (秒, 值, 缓动, 参数)
        let mut raw: Vec<(f64, &Value, Ease, Option<f64>)> = Vec::new();
        let one = |t: f64, v: &'_ Value| (t, Ease::named(v["easing"].as_str().unwrap_or("linear")), v["easingArgs"][0].as_f64());
        match v {
            Value::Null => return Self::default(),
            Value::Object(o) if !o.contains_key("vector") => {
                for (t, k) in o {
                    let t = t.parse().unwrap_or(0.0);
                    if k.is_object() && k.get("vector").is_none() {
                        let inner = |v: &'_ Value| v.get("vector").is_some();
                        if let Some(p) = k.get("pre") {
                            raw.push((if t == 0.0 { t } else { t - 0.001 }, if inner(p) { &p["vector"] } else { p }, Ease::LINEAR, None));
                        }
                        if let Some(p) = k.get("post") {
                            raw.push((t, if inner(p) { &p["vector"] } else { p }, Ease::named(k["lerp_mode"].as_str().unwrap_or("linear")), None));
                        }
                    } else if k.is_object() {
                        let (t, e, a) = one(t, k);
                        raw.push((t, &k["vector"], e, a));
                    } else {
                        raw.push((t, k, Ease::LINEAR, None));
                    }
                }
            }
            Value::Object(_) => raw.push((0.0, &v["vector"], Ease::LINEAR, None)),
            _ => raw.push((0.0, v, Ease::LINEAR, None)),
        }
        raw.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut list: Vec<Key> = Vec::with_capacity(raw.len());
        let mut last = 0.0;
        for (t, v, ease, arg) in raw {
            let to = value(v, turn);
            let from = list.last().map_or_else(|| to.clone(), |k| k.to.clone());
            list.push(Key { end: t * 20.0, len: (t - last) * 20.0, from, to, ease, arg, around: None });
            last = t;
        }
        if let [k] = &mut list[..] {
            k.ease = Ease::LINEAR;
        }
        for i in 0..list.len() {
            if list[i].ease == Ease::SPLINE {
                let a = if i < 2 { list[i].from.clone() } else { list[i - 2].to.clone() };
                let b = list.get(i + 1).unwrap_or(&list[i]).to.clone();
                list[i].around = Some(Box::new([a, b]));
            }
        }
        Self { list, turn }
    }
}

fn radians(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, -v.y, v.z) * (std::f32::consts::PI / 180.0)
}

fn value(v: &Value, turn: bool) -> Val {
    let one = |v: &Value| match v {
        Value::String(s) => Expr::parse(s).unwrap_or(Expr::Num(0.0)),
        v => Expr::Num(v.as_f64().unwrap_or(0.0)),
    };
    let e = if v.is_array() { [one(&v[0]), one(&v[1]), one(&v[2])] } else { [one(v), one(v), one(v)] };
    if let [Some(x), Some(y), Some(z)] = [0, 1, 2].map(|i| e[i].fixed()) {
        let v = Vec3::new(x as f32, y as f32, z as f32);
        return Val::Fixed(if turn { radians(v) } else { v });
    }
    Val::Expr(Box::new(e))
}

/// 一个模型能放的全部动作。
#[derive(Default, Clone)]
pub struct AnimSet {
    map: HashMap<Arc<str>, Arc<Anim>>,
}

impl AnimSet {
    /// 读一个文件，骨头按名字对到这个模型上；模型里没有的骨头丢掉。
    pub fn parse(json: &[u8], model: &Model) -> Result<Self, String> {
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let mut map = HashMap::new();
        for (name, a) in v["animations"].as_object().into_iter().flatten() {
            let name: Arc<str> = name.as_str().into();
            let mut tracks = Vec::new();
            let mut last = 0f64;
            for (b, t) in a["bones"].as_object().into_iter().flatten() {
                let (rot, pos, scale) = (Keys::parse(&t["rotation"], true), Keys::parse(&t["position"], false), Keys::parse(&t["scale"], false));
                last = [&rot, &pos, &scale].iter().filter_map(|k| k.list.last()).fold(last, |m, k| m.max(k.end));
                if let Some(bone) = model.find(b) {
                    tracks.push(Track { bone, rot, pos, scale });
                }
            }
            let len = a["animation_length"].as_f64().map_or(if last == 0.0 { f64::MAX } else { last }, |l| l * 20.0);
            let looped = match &a["loop"] {
                Value::Bool(true) => Loop::Loop,
                Value::String(s) if s == "loop" || s == "true" => Loop::Loop,
                Value::String(s) if s == "hold_on_last_frame" => Loop::Hold,
                _ => Loop::Once,
            };
            let mut events = Vec::new();
            for (key, what) in [("sound_effects", What::Sound), ("particle_effects", What::Particle), ("timeline", What::Custom)] {
                for (t, e) in a[key].as_object().into_iter().flatten() {
                    let at = t.parse::<f64>().unwrap_or(0.0) * 20.0;
                    let list = if let Value::Array(l) = e { &l[..] } else { std::slice::from_ref(e) };
                    events.extend(list.iter().filter_map(|e| e["effect"].as_str().or(e.as_str())).map(|s| Event { at, what, text: s.into() }));
                }
            }
            map.insert(name.clone(), Arc::new(Anim { name, len, looped, tracks, events }));
        }
        Ok(Self { map })
    }

    /// 自己没有的动作用那边的。
    pub fn fallback(&mut self, other: &Self) {
        for (k, v) in &other.map {
            self.map.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }

    pub fn get(&self, name: &str) -> Option<&Arc<Anim>> {
        self.map.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.map.keys().map(|k| &**k)
    }
}
