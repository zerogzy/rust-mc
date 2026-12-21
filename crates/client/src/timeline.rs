//! 原版 26.3 的环境属性时间线（data/minecraft/timeline/day.json），照 KeyframeTrackSampler / EasingType 写。
//!
//! - 有周期时：首尾两个关键帧跨周期相连（最后一帧 → 下一周期的第一帧）。
//! - 段内 alpha 先过缓动（linear / constant / cubic_bezier），再插值。
//! - 颜色在 sRGB 数值上逐通道线性插值（ARGB.srgbLerp）；数值直接插值。
//! - modifier：multiply（逐通道乘到基础值上）、maximum、or、override（直接替换）。

use serde_json::Value;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
enum Ease {
    Linear,
    Constant,
    Bezier { ax: f32, bx: f32, cx: f32, ay: f32, by: f32, cy: f32 },
}

impl Ease {
    fn bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        // curveFromControls：(3v1 - 3v2 + 1, -6v1 + 3v2, 3v1)
        let c = |v1: f32, v2: f32| (3.0 * v1 - 3.0 * v2 + 1.0, -6.0 * v1 + 3.0 * v2, 3.0 * v1);
        let (ax, bx, cx) = c(x1, x2);
        let (ay, by, cy) = c(y1, y2);
        Ease::Bezier { ax, bx, cx, ay, by, cy }
    }

    fn apply(&self, x: f32) -> f32 {
        match *self {
            Ease::Linear => x,
            Ease::Constant => 0.0,
            Ease::Bezier { ax, bx, cx, ay, by, cy } => {
                let sample = |a: f32, b: f32, c: f32, t: f32| ((a * t + b) * t + c) * t;
                let grad = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
                // solveT：牛顿迭代 4 次，步长限制 0.25，不收敛再二分。
                let mut t = x;
                for _ in 0..4 {
                    let err = sample(ax, bx, cx, t) - x;
                    if err.abs() < 1.0e-5 {
                        return sample(ay, by, cy, t);
                    }
                    let g = grad(t);
                    if g < 1.0e-5 {
                        break;
                    }
                    t -= (err / g).clamp(-0.25, 0.25);
                }
                let (mut t0, mut t1) = (0.0f32, 1.0f32);
                let mut tt = t;
                let mut guard = 0;
                while t0 < t1 && guard < 64 {
                    let err = sample(ax, bx, cx, tt) - x;
                    if err.abs() < 1.0e-5 {
                        break;
                    }
                    if err < 0.0 {
                        t0 = tt;
                    } else {
                        t1 = tt;
                    }
                    tt = (t1 + t0) / 2.0;
                    guard += 1;
                }
                sample(ay, by, cy, tt)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Modifier {
    Override,
    Multiply,
    Maximum,
    Or,
}

#[derive(Clone, Debug)]
struct Track {
    ease: Ease,
    modifier: Modifier,
    keys: Vec<(i32, [f32; 4])>,
}

/// 解析颜色：#RRGGBB → (r,g,b,1)；#AARRGGBB → (r,g,b,a)，都是 0..1 的 sRGB 数值。
pub fn parse_color(s: &str) -> Option<[f32; 4]> {
    let h = s.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    let c = |sh: u32| ((v >> sh) & 0xff) as f32 / 255.0;
    match h.len() {
        6 => Some([c(16), c(8), c(0), 1.0]),
        8 => Some([c(16), c(8), c(0), c(24)]),
        _ => None,
    }
}

fn parse_value(v: &Value) -> Option<[f32; 4]> {
    if let Some(s) = v.as_str() {
        return parse_color(s);
    }
    if let Some(b) = v.as_bool() {
        let f = if b { 1.0 } else { 0.0 };
        return Some([f, 0.0, 0.0, 0.0]);
    }
    v.as_f64().map(|f| [f as f32, 0.0, 0.0, 0.0])
}

pub struct Timeline {
    period: i32,
    tracks: HashMap<String, Track>,
}

impl Timeline {
    pub fn parse(json: &Value) -> Option<Self> {
        let period = json.get("period_ticks")?.as_i64()? as i32;
        let mut tracks = HashMap::new();
        for (name, t) in json.get("tracks")?.as_object()? {
            let ease = match t.get("ease") {
                None => Ease::Linear,
                Some(Value::String(s)) if s == "constant" => Ease::Constant,
                Some(Value::String(_)) => Ease::Linear,
                Some(o) => match o.get("cubic_bezier").and_then(|b| b.as_array()) {
                    Some(b) if b.len() == 4 => {
                        let f = |i: usize| b[i].as_f64().unwrap_or(0.0) as f32;
                        Ease::bezier(f(0), f(1), f(2), f(3))
                    }
                    _ => Ease::Linear,
                },
            };
            let modifier = match t.get("modifier").and_then(|m| m.as_str()) {
                Some("multiply") => Modifier::Multiply,
                Some("maximum") => Modifier::Maximum,
                Some("or") => Modifier::Or,
                _ => Modifier::Override,
            };
            let mut keys = Vec::new();
            for k in t.get("keyframes").and_then(|k| k.as_array()).into_iter().flatten() {
                if let (Some(tick), Some(v)) = (k.get("ticks").and_then(|t| t.as_i64()), k.get("value").and_then(parse_value)) {
                    keys.push((tick as i32, v));
                }
            }
            if !keys.is_empty() {
                let short = name.trim_start_matches("minecraft:").to_string();
                tracks.insert(short, Track { ease, modifier, keys });
            }
        }
        Some(Self { period, tracks })
    }

    /// KeyframeTrackSampler.sample
    fn sample(&self, t: &Track, ticks: i64) -> [f32; 4] {
        if t.keys.len() == 1 {
            return t.keys[0].1;
        }
        let p = self.period;
        let first = t.keys[0];
        let last = *t.keys.last().unwrap();
        let mut segs: Vec<((i32, [f32; 4]), (i32, [f32; 4]))> = Vec::with_capacity(t.keys.len() + 1);
        segs.push(((last.0 - p, last.1), (first.0, first.1)));
        for w in t.keys.windows(2) {
            segs.push((w[0], w[1]));
        }
        segs.push(((last.0, last.1), (first.0 + p, first.1)));
        let s = ticks.rem_euclid(p as i64) as i32;
        let seg = segs.iter().find(|seg| s < seg.1.0).copied().unwrap_or(*segs.last().unwrap());
        let ((ft, fv), (tt, tv)) = seg;
        if s <= ft {
            return fv;
        }
        if s >= tt {
            return tv;
        }
        let a = t.ease.apply((s - ft) as f32 / (tt - ft) as f32);
        [fv[0] + (tv[0] - fv[0]) * a, fv[1] + (tv[1] - fv[1]) * a, fv[2] + (tv[2] - fv[2]) * a, fv[3] + (tv[3] - fv[3]) * a]
    }

    /// 属性值 = 基础值 与 时间线轨道按 modifier 合成（没有这条轨道就是基础值）。
    pub fn eval(&self, name: &str, base: [f32; 4], ticks: i64) -> [f32; 4] {
        let Some(t) = self.tracks.get(name) else { return base };
        let v = self.sample(t, ticks);
        match t.modifier {
            Modifier::Override => v,
            Modifier::Multiply => [base[0] * v[0], base[1] * v[1], base[2] * v[2], base[3] * v[3]],
            Modifier::Maximum => [base[0].max(v[0]), base[1].max(v[1]), base[2].max(v[2]), base[3].max(v[3])],
            Modifier::Or => [if base[0] > 0.5 || v[0] > 0.5 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
        }
    }
}
