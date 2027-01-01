//! 坐标、朝向、锚点，照抄原版 26.3 `commands/arguments/coordinates/*`、`EntityAnchorArgument`、`util/Mth`（design.md D1）。

use super::source::Source;
use super::{Host, entity};
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;
use glam::{DVec3, IVec3};

type Res<T> = Result<T, CommandError>;

/// `Mth.sin`：表里的值，角度量化成 65536 份。
fn sin_at(i: f64) -> f32 {
    ((i as i64 & 65535) as f64 / 10430.378350470453).sin() as f32
}
pub(crate) fn sin(a: f32) -> f32 {
    sin_at(a as f64 * 10430.378350470453)
}
fn cos(a: f32) -> f32 {
    sin_at(a as f64 * 10430.378350470453 + 16384.0)
}

/// `Mth.wrapDegrees`
pub(crate) fn wrap(d: f32) -> f32 {
    let a = d % 360.0;
    if a >= 180.0 {
        a - 360.0
    } else if a < -180.0 {
        a + 360.0
    } else {
        a
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Anchor {
    Feet,
    Eyes,
}

/// `Coordinates`
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Coords {
    /// 三个 (是不是相对的, 值)；朝向是 (俯仰, 偏航, _)。
    World([(bool, f64); 3]),
    /// 左、上、前。
    Local([f64; 3]),
}

impl Coords {
    pub fn pos(&self, s: &Source, host: &dyn Host) -> DVec3 {
        match self {
            Coords::World(c) => {
                let at = |(rel, v): (bool, f64), o: f64| if rel { v + o } else { v };
                DVec3::new(at(c[0], s.pos.x), at(c[1], s.pos.y), at(c[2], s.pos.z))
            }
            Coords::Local([left, up, forwards]) => {
                const D: f32 = (std::f64::consts::PI / 180.0) as f32;
                let (yaw, pitch) = ((s.yaw + 90.0) * D, -s.pitch * D);
                let lift = (-s.pitch + 90.0) * D;
                let v = |a: f32, b: f32, c: f32| DVec3::new(a as f64, b as f64, c as f64);
                let f = v(cos(yaw) * cos(pitch), sin(pitch), sin(yaw) * cos(pitch));
                let u = v(cos(yaw) * cos(lift), sin(lift), sin(yaw) * cos(lift));
                let l = -f.cross(u);
                s.anchor_pos(host) + f * *forwards + u * *up + l * *left
            }
        }
    }

    /// `getBlockPos`
    pub fn block(&self, s: &Source, host: &dyn Host) -> IVec3 {
        self.pos(s, host).floor().as_ivec3()
    }

    /// (偏航, 俯仰)
    pub fn rotation(&self, s: &Source) -> (f32, f32) {
        match self {
            Coords::World(c) => {
                let at = |(rel, v): (bool, f64), o: f32| if rel { (v + o as f64) as f32 } else { v as f32 };
                (at(c[1], s.yaw), at(c[0], s.pitch))
            }
            Coords::Local(_) => (0.0, 0.0),
        }
    }
}

/// 传送时怎么说朝向，先偏航后俯仰，每个是 (相对不相对, 数)。相对的由客户端加在自己的朝向上：他在传送到之前转的头不会被转回去
/// （`Relative.Y_ROT`、`X_ROT`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn(pub [(bool, f32); 2]);

/// 只转头。看实体时也带上服务端算出的坐标，客户端没有这个实体时用。
#[derive(Clone, Copy, Debug)]
pub enum Rotation {
    Angles(Turn),
    Look { eyes: bool, at: DVec3, target: Option<(entity::EntityId, bool)> },
}

impl Turn {
    /// 保持他自己的（`Relative.ROTATION`）。
    pub const KEEP: Turn = Turn([(true, 0.0); 2]);

    /// 就朝这边。
    pub fn to([y_rot, x_rot]: [f32; 2]) -> Self {
        Turn([(false, y_rot), (false, x_rot)])
    }
}

/// `WorldCoordinate.parseDouble`、`parseInt`
fn axis(r: &mut Reader, int: bool, center: bool) -> Res<(bool, f64)> {
    match r.peek() {
        Some('^') => return Err(r.error("argument.pos.mixed", &[])),
        None => return Err(r.error(if int { "argument.pos.missing.int" } else { "argument.pos.missing.double" }, &[])),
        _ => {}
    }
    let relative = r.peek() == Some('~');
    if relative {
        r.cursor += 1;
    }
    if r.peek().is_none_or(|c| c == ' ') {
        // 相对的可以不写数；绝对的前面已经保证不是结尾，这里是空格（连着两个空格）
        return Ok((relative, if !relative && center { 0.5 } else { 0.0 }));
    }
    if int && !relative {
        return Ok((false, r.read_number::<i32>("parsing.int.expected", "parsing.int.invalid")? as f64));
    }
    let start = r.cursor;
    let mut v = r.read_number::<f64>("parsing.double.expected", "parsing.double.invalid")?;
    if center && !relative && !r.text[start..r.cursor].contains(&'.') {
        v += 0.5;
    }
    Ok((relative, v))
}

fn local_axis(r: &mut Reader, start: usize) -> Res<f64> {
    match r.peek() {
        None => Err(r.error("argument.pos.missing.double", &[])),
        Some('^') => {
            r.cursor += 1;
            if r.peek().is_none_or(|c| c == ' ') { Ok(0.0) } else { r.read_number("parsing.double.expected", "parsing.double.invalid") }
        }
        _ => Err(r.error_at(start, "argument.pos.mixed", &[])),
    }
}

fn three<T: Copy>(r: &mut Reader, mut f: impl FnMut(&mut Reader, usize) -> Res<T>) -> Res<[T; 3]> {
    let start = r.cursor;
    let mut out = [f(r, 0)?; 3];
    for (i, o) in out.iter_mut().enumerate().skip(1) {
        if r.peek() != Some(' ') {
            return Err(r.error_at(start, "argument.pos3d.incomplete", &[]));
        }
        r.cursor += 1;
        *o = f(r, i)?;
    }
    Ok(out)
}

/// `Vec3Argument`、`BlockPosArgument`（`int` 为真）。`center`：x、z 写整数时挪到格子中间。
pub(crate) fn read(r: &mut Reader, int: bool, center: bool) -> Res<Coords> {
    let start = r.cursor;
    if r.peek() == Some('^') {
        return three(r, |r, _| local_axis(r, start)).map(Coords::Local);
    }
    three(r, |r, i| axis(r, int, center && i != 1)).map(Coords::World)
}

/// `ColumnPosArgument`（`int` 为真）、`Vec2Argument.vec2()`：只有 x、z，y 是执行者的。
pub(crate) fn read_flat(r: &mut Reader, int: bool) -> Res<Coords> {
    let start = r.cursor;
    if !r.can_read(1) {
        return Err(r.error("argument.pos2d.incomplete", &[]));
    }
    let x = axis(r, int, !int)?;
    if r.peek() != Some(' ') {
        return Err(r.error_at(start, "argument.pos2d.incomplete", &[]));
    }
    r.cursor += 1;
    let z = axis(r, int, !int)?;
    Ok(Coords::World([x, (true, 0.0), z]))
}

/// `RotationArgument`：先偏航后俯仰。
pub(crate) fn read_rotation(r: &mut Reader) -> Res<Coords> {
    let start = r.cursor;
    if !r.can_read(1) {
        return Err(r.error("argument.rotation.incomplete", &[]));
    }
    let yaw = axis(r, false, false)?;
    if r.peek() != Some(' ') {
        return Err(r.error_at(start, "argument.rotation.incomplete", &[]));
    }
    r.cursor += 1;
    let pitch = axis(r, false, false)?;
    Ok(Coords::World([pitch, yaw, (true, 0.0)]))
}

/// 从 `from` 看 `to` 的 (偏航, 俯仰)（`CommandSourceStack.facing`、`Entity.lookAt`）。
pub fn look(from: DVec3, to: DVec3) -> (f32, f32) {
    let d = to - from;
    let flat = (d.x * d.x + d.z * d.z).sqrt();
    let deg = |a: f64| a.to_degrees() as f32;
    (wrap(deg(d.z.atan2(d.x)) - 90.0), wrap(-deg(d.y.atan2(flat))))
}

/// `Anchor.apply(entity)`
pub(crate) fn anchored(e: &entity::Entity, a: Anchor) -> DVec3 {
    if a == Anchor::Eyes { e.pos + DVec3::Y * e.eye } else { e.pos }
}
