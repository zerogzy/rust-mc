//! 缓动曲线（EasingType）。

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Curve {
    Linear,
    Step,
    Sine,
    Pow(u8),
    Expo,
    Circ,
    Back,
    Elastic,
    Bounce,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    In,
    Out,
    InOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ease(Option<(Curve, Way)>);

impl Ease {
    pub const LINEAR: Self = Self(Some((Curve::Linear, Way::In)));
    pub const SPLINE: Self = Self(None);
    pub const IN_OUT_SINE: Self = Self(Some((Curve::Sine, Way::InOut)));

    pub fn named(s: &str) -> Self {
        let s = s.to_ascii_lowercase();
        if s == "catmullrom" {
            return Self::SPLINE;
        }
        if s == "step" {
            return Self(Some((Curve::Step, Way::In)));
        }
        let (way, rest) = if let Some(r) = s.strip_prefix("easeinout") {
            (Way::InOut, r)
        } else if let Some(r) = s.strip_prefix("easeout") {
            (Way::Out, r)
        } else if let Some(r) = s.strip_prefix("easein") {
            (Way::In, r)
        } else {
            return Self::LINEAR;
        };
        let c = match rest {
            "sine" => Curve::Sine,
            "quad" => Curve::Pow(2),
            "cubic" => Curve::Pow(3),
            "quart" => Curve::Pow(4),
            "quint" => Curve::Pow(5),
            "expo" => Curve::Expo,
            "circ" => Curve::Circ,
            "back" => Curve::Back,
            "elastic" => Curve::Elastic,
            "bounce" => Curve::Bounce,
            _ => return Self::LINEAR,
        };
        Self(Some((c, way)))
    }

    pub fn at(self, t: f64, arg: Option<f64>) -> f64 {
        let Some((c, way)) = self.0 else {
            return in_out(t, spline_unit);
        };
        let f = |t: f64| curve(c, t, arg);
        match way {
            Way::In => f(t),
            Way::Out => 1.0 - f(1.0 - t),
            Way::InOut => in_out(t, f),
        }
    }
}

fn in_out(t: f64, f: impl Fn(f64) -> f64) -> f64 {
    if t < 0.5 { f(t * 2.0) / 2.0 } else { 1.0 - f((1.0 - t) * 2.0) / 2.0 }
}

fn spline_unit(n: f64) -> f64 {
    0.5 * (2.0 * (n + 1.0) + 2.0 + (2.0 * n - 5.0 * (n + 1.0) + 4.0 * (n + 2.0) - (n + 3.0)) + (3.0 * (n + 1.0) - n - 3.0 * (n + 2.0) + (n + 3.0)))
}

fn curve(c: Curve, t: f64, arg: Option<f64>) -> f64 {
    match c {
        Curve::Linear => t,
        Curve::Sine => 1.0 - (t * PI / 2.0).cos(),
        Curve::Pow(n) => t.powi(n as i32),
        Curve::Expo => 2f64.powf(10.0 * (t - 1.0)),
        Curve::Circ => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
        Curve::Back => {
            let n = arg.unwrap_or(1.0) * 1.70158;
            t * t * ((n + 1.0) * t - n)
        }
        Curve::Elastic => 1.0 - (t * PI / 2.0).cos().powi(3) * (t * arg.unwrap_or(1.0) * PI).cos(),
        Curve::Bounce => {
            let n = arg.unwrap_or(0.5);
            let a = 7.5625 * t * t;
            let b = 30.25 * n * (t - 6.0 / 11.0).powi(2) + 1.0 - n;
            let c = 121.0 * n * n * (t - 9.0 / 11.0).powi(2) + 1.0 - n * n;
            let d = 484.0 * n * n * n * (t - 10.5 / 11.0).powi(2) + 1.0 - n * n * n;
            a.min(b).min(c).min(d)
        }
        // 分几级台阶，停在每级的左边。
        Curve::Step => {
            let n = arg.unwrap_or(2.0).max(2.0).floor();
            (t.max(0.0) * n).floor().min(n - 1.0) / n
        }
    }
}

/// 过四个点的样条。
pub fn spline(d: f64, a: f64, b: f64, c: f64, e: f64) -> f64 {
    0.5 * (2.0 * b + (c - a) * d + (2.0 * a - 5.0 * b + 4.0 * c - e) * d * d + (3.0 * b - a - 3.0 * c + e) * d * d * d)
}
