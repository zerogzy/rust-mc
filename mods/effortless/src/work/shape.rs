//! 建造模式的形状：点几下、每一下怎么从视线算出方块位置（trace），最后围出哪些格子（collect）。
//! 照 Effortless Building 的 building/structure/builder（BlockStructure、Single、Line、Square、Wall、Floor、Cuboid、
//! DiagonalLine、DiagonalWall、SlopeFloor、Circle、Cylinder、Sphere、Pyramid、Cone）一条条抄的算法；只是不建对象，直接算。

use glam::{DVec3, IVec3};
use modapi::building::world;
use serde::{Deserialize, Serialize};
use world::fast::Set;

/// 一次点击落在哪：方块、点中的面（法向）、点在哪、是不是从里面点的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub pos: IVec3,
    pub face: IVec3,
    pub point: DVec3,
    pub inside: bool,
}

/// 建造模式（BuildMode，按轮盘上的顺序；穹顶原版也没开，不做）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Mode {
    #[default]
    Disabled,
    Single,
    Line,
    Wall,
    Floor,
    Cuboid,
    DiagonalLine,
    DiagonalWall,
    SlopeFloor,
    Circle,
    Cylinder,
    Sphere,
    Pyramid,
    Cone,
}

pub const MODES: [Mode; 14] = [
    Mode::Disabled,
    Mode::Single,
    Mode::Line,
    Mode::Wall,
    Mode::Floor,
    Mode::Cuboid,
    Mode::DiagonalLine,
    Mode::DiagonalWall,
    Mode::SlopeFloor,
    Mode::Circle,
    Mode::Cylinder,
    Mode::Sphere,
    Mode::Pyramid,
    Mode::Cone,
];

/// 轮盘上的分类色（BuildMode.Category）。
pub fn tint(m: Mode) -> [f32; 4] {
    use Mode::*;
    match m {
        Disabled | Single | Line => [0.0, 0.5, 1.0, 0.5],
        Wall | Floor | Cuboid => [1.0, 0.54, 0.24, 0.5],
        DiagonalLine | DiagonalWall | SlopeFloor => [0.56, 0.28, 0.87, 0.5],
        Circle | Cylinder | Sphere => [0.29, 0.76, 0.3, 0.5],
        Pyramid | Cone => [0.83, 0.87, 0.23, 0.5],
    }
}

impl Mode {
    pub fn index(self) -> usize {
        MODES.iter().position(|&m| m == self).unwrap()
    }
    pub fn name(self) -> &'static str {
        ["disabled", "single", "line", "wall", "floor", "cuboid", "diagonal_line", "diagonal_wall", "slope_floor", "circle", "cylinder", "sphere", "pyramid", "cone"][self.index()]
    }
    pub fn next(self) -> Mode {
        MODES[(self.index() + 1) % MODES.len()]
    }
    pub fn previous(self) -> Mode {
        MODES[(self.index() + MODES.len() - 1) % MODES.len()]
    }
    /// 要点几下（traceSize）。
    pub fn clicks(self) -> usize {
        use Mode::*;
        match self {
            Disabled | Single => 1,
            Line | Wall | Floor | DiagonalLine | Circle => 2,
            _ => 3,
        }
    }
    /// 这个模式有哪些选项（BuildMode 的 supportedFeatures，按原版列的顺序）。
    pub fn features(self) -> &'static [Feature] {
        use Feature::*;
        use Mode::*;
        match self {
            Line => &[LineDirection],
            Wall | Floor => &[PlaneFilling, PlaneLength],
            Cuboid => &[CubeFilling, PlaneFacing, PlaneLength],
            DiagonalWall => &[PlaneLength],
            SlopeFloor => &[RaisedEdge, PlaneLength],
            Circle | Cylinder | Sphere => &[CircleStart, PlaneFilling, PlaneFacing, PlaneLength],
            Pyramid => &[PlaneFilling, PlaneLength],
            Cone => &[CircleStart],
            _ => &[],
        }
    }
}

/// 选项的种类（BuildFeatures）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    CircleStart,
    CubeFilling,
    PlaneFacing,
    PlaneFilling,
    PlaneLength,
    LineDirection,
    RaisedEdge,
}

impl Feature {
    pub fn category(self) -> &'static str {
        match self {
            Feature::CircleStart => "circle_start",
            Feature::CubeFilling => "cube_filling",
            Feature::PlaneFacing => "plane_facing",
            Feature::PlaneFilling => "plane_filling",
            Feature::PlaneLength => "plane_length",
            Feature::LineDirection => "line_direction",
            Feature::RaisedEdge => "raised_edge",
        }
    }
    /// 每个取值的名字（贴图 option/<名字>.png、文字 effortless.action.<名字>）。
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Feature::CircleStart => &["circle_start_corner", "circle_start_center"],
            Feature::CubeFilling => &["cube_filled", "cube_hollow", "cube_skeleton"],
            Feature::PlaneFacing => &["face_both", "face_vertical", "face_horizontal"],
            Feature::PlaneFilling => &["plane_filled", "plane_hollow"],
            Feature::PlaneLength => &["plane_length_variable", "plane_length_equal"],
            Feature::LineDirection => &["line_direction_all", "line_direction_floor", "line_direction_axis_y", "line_direction_axis_z", "line_direction_axis_x"],
            Feature::RaisedEdge => &["raise_short_edge", "raise_long_edge"],
        }
    }
}

/// 一个模式的全部选项（下标 = Feature::names 里第几个）。每个模式各记一份（原版 structureMap）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Features {
    pub circle_start: u8,
    pub cube_filling: u8,
    pub plane_facing: u8,
    pub plane_filling: u8,
    pub plane_length: u8,
    pub line_direction: u8,
    pub raised_edge: u8,
}

impl Features {
    pub fn get(&self, f: Feature) -> u8 {
        match f {
            Feature::CircleStart => self.circle_start,
            Feature::CubeFilling => self.cube_filling,
            Feature::PlaneFacing => self.plane_facing,
            Feature::PlaneFilling => self.plane_filling,
            Feature::PlaneLength => self.plane_length,
            Feature::LineDirection => self.line_direction,
            Feature::RaisedEdge => self.raised_edge,
        }
    }
    pub fn set(&mut self, f: Feature, v: u8) {
        let v = v.min(f.names().len() as u8 - 1);
        match f {
            Feature::CircleStart => self.circle_start = v,
            Feature::CubeFilling => self.cube_filling = v,
            Feature::PlaneFacing => self.plane_facing = v,
            Feature::PlaneFilling => self.plane_filling = v,
            Feature::PlaneLength => self.plane_length = v,
            Feature::LineDirection => self.line_direction = v,
            Feature::RaisedEdge => self.raised_edge = v,
        }
    }
    fn center(&self) -> bool {
        self.circle_start == 1
    }
    fn hollow(&self) -> bool {
        self.plane_filling == 1
    }
    fn equal(&self) -> bool {
        self.plane_length == 1
    }
    /// PlaneFacing 的轴：BOTH xyz、VERTICAL xz、HORIZONTAL y。
    fn facing_axes(&self) -> &'static [usize] {
        match self.plane_facing {
            1 => &[0, 2],
            2 => &[1],
            _ => &[0, 1, 2],
        }
    }
    /// LineDirection 的轴：ALL xyz、FLOOR xz、AXIS_Y、AXIS_Z、AXIS_X。
    fn line_axes(&self) -> &'static [usize] {
        match self.line_direction {
            1 => &[0, 2],
            2 => &[1],
            3 => &[2],
            4 => &[0],
            _ => &[0, 1, 2],
        }
    }
}

/// 视线（getEntityLookAngleGap 之前的原始方向）。
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    pub eye: DVec3,
    pub look: DVec3,
}

/// 第一下怎么点：射线打到的方块（None = 没打到，原版 MISS）、那格能不能直接替换。
pub struct First<'a> {
    pub ray: &'a dyn Fn() -> Option<Hit>,
    pub replaceable: &'a dyn Fn(IVec3) -> bool,
    /// 这一下是放 / 粘贴（不是挖、交互、复制）。
    pub placing: bool,
    /// 快速替换：直接用点中的那格。
    pub quick: bool,
    /// 手里是装了东西的桶，交互时也往外挪一格。
    pub bucket: bool,
}

/// 一下的结果：打到了 / 没打到东西（MISS）/ 这一下算不出来（null）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Traced {
    Hit(Hit),
    Miss,
    None,
}

/// Single.traceSingle。
pub fn trace_single(f: &First) -> Traced {
    let Some(h) = (f.ray)() else { return Traced::Miss };
    let replace = f.quick || (f.replaceable)(h.pos);
    if (f.bucket || f.placing) && !replace { Traced::Hit(Hit { pos: h.pos + h.face, ..h }) } else { Traced::Hit(h) }
}

fn gap(look: DVec3) -> DVec3 {
    let fix = |mut v: f64| {
        if v.abs() < 0.01 {
            v = 0.01;
        }
        if (v - 1.0).abs() < 0.01 {
            v = 0.99;
        }
        if (v + 1.0).abs() < 0.01 {
            v = -0.99;
        }
        v
    };
    DVec3::new(fix(look.x), fix(look.y), fix(look.z)).normalize()
}

/// Java Math.round(double)。
fn jround(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn snap(start: f64, eye: f64, look: f64) -> f64 {
    if eye >= start + 0.5 {
        start + 0.5
    } else if eye <= start - 0.5 {
        start - 0.5
    } else if look > 0.0 {
        start + 0.5
    } else if look < 0.0 {
        start - 0.5
    } else {
        start
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// AxisCriteria（墙用的）：线 = 面上的点。
    Plain,
    /// NearestLineCriteria：取最长的那根轴。
    Nearest,
    /// NearestAxisLineCriteria：只在给的轴里取最长。
    Axes(&'static [usize]),
}

/// BlockStructure.AxisCriteria 和它的几个子类。
struct Criteria {
    axis: usize,
    center: DVec3,
    eye: DVec3,
    look: DVec3,
    kind: Kind,
}

const REACH: f64 = 1024.0;

impl Criteria {
    fn new(axis: usize, e: &Eye, center: DVec3, kind: Kind) -> Self {
        Self { axis, center, eye: e.eye, look: gap(e.look), kind }
    }
    fn start(&self) -> DVec3 {
        let (c, e, l) = (self.center, self.eye, self.look);
        DVec3::new(jround(snap(c.x, e.x, l.x)), jround(snap(c.y, e.y, l.y)), jround(snap(c.z, e.z, l.z)))
    }
    fn plane(&self) -> DVec3 {
        let s = self.start();
        let (e, l) = (self.eye, self.look);
        let a = self.axis;
        let t = (s[a] - e[a]) / l[a];
        let mut p = e + l * t;
        p[a] = s[a];
        p
    }
    fn line(&self) -> DVec3 {
        let pos = self.center;
        let bound = self.plane();
        let size = (bound - pos).abs();
        let axes: &[usize] = match self.kind {
            Kind::Plain => return bound,
            Kind::Nearest => &[0, 1, 2],
            Kind::Axes(a) => a,
        };
        if axes.is_empty() {
            return pos;
        }
        let pick = |i: usize| if axes.contains(&i) { size[i] } else { f64::MIN_POSITIVE };
        let longest = pick(0).max(pick(1).max(pick(2)));
        for i in 0..3 {
            if longest == size[i] && axes.contains(&i) {
                let mut v = pos;
                v[i] = bound[i];
                return v;
            }
        }
        pos
    }
    fn eye_sq(&self) -> f64 {
        (self.plane() - self.eye).length_squared()
    }
    fn line_sq(&self) -> f64 {
        (self.plane() - self.line()).length_squared()
    }
    fn threshold(&self) -> f64 {
        match self.kind {
            Kind::Plain => 0.0,
            _ if self.axis == 1 => 0.0,
            _ => 2.0,
        }
    }
    fn in_range(&self) -> bool {
        let d = self.eye_sq();
        (self.plane() - self.eye).dot(self.look) > 0.0 && d > self.threshold() && d < REACH * REACH
    }
    fn convert(&self, pos: IVec3) -> Hit {
        let l = self.look;
        // Direction.getNearest(look).getOpposite()
        let i = (0..3).max_by(|&a, &b| l[a].abs().total_cmp(&l[b].abs())).unwrap();
        let mut face = IVec3::ZERO;
        face[i] = if l[i] > 0.0 { -1 } else { 1 };
        Hit { pos, face, point: self.eye + l * 0.001, inside: true }
    }
    fn trace_plane(&self) -> Hit {
        let off = self.start() - self.center;
        let mut p = self.plane();
        p[self.axis] -= off[self.axis];
        self.convert(p.floor().as_ivec3())
    }
    fn trace_line(&self) -> Hit {
        self.convert(self.line().floor().as_ivec3())
    }
    /// 墙：离视线最正的那面（Wall.WallCriteria.angle）。
    fn angle(&self) -> f64 {
        let w = self.plane() - self.start();
        (w.x * self.look.x).abs() + (w.z * self.look.z).abs()
    }
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

fn axis_sign(v: i32) -> i32 {
    if v == 0 { 1 } else { v.signum() }
}

/// BlockStructure.transformUniformLengthInteraction：等长时把两边拉成一样长。
fn uniform(start: IVec3, end: Option<Hit>, equal: bool) -> Option<Hit> {
    let end = end?;
    if !equal {
        return Some(end);
    }
    let d = end.pos - start;
    if d == IVec3::ZERO || (d.x == 0 && d.y == 0) || (d.x == 0 && d.z == 0) || (d.y == 0 && d.z == 0) {
        return Some(end);
    }
    let m = |a: i32, b: i32| a.abs().max(b.abs());
    let nd = if d.x == 0 {
        IVec3::new(d.x, axis_sign(d.y) * m(d.y, d.z), axis_sign(d.z) * m(d.y, d.z))
    } else if d.z == 0 {
        IVec3::new(axis_sign(d.x) * m(d.x, d.y), axis_sign(d.y) * m(d.x, d.y), d.z)
    } else if d.y == 0 {
        IVec3::new(axis_sign(d.x) * m(d.x, d.z), d.y, axis_sign(d.z) * m(d.x, d.z))
    } else {
        return Some(end);
    };
    Some(Hit { pos: start + nd, ..end })
}

/// Line.traceLine：从 start 沿给的轴拉线。
fn trace_line(e: &Eye, start: IVec3, axes: &'static [usize]) -> Option<Hit> {
    let c = center(start);
    (0..3)
        .map(|a| Criteria::new(a, e, c, Kind::Axes(axes)))
        .filter(|c| c.in_range())
        .min_by(|a, b| a.line_sq().total_cmp(&b.line_sq()))
        .map(|c| c.trace_line())
}

/// Square.traceSquare。
fn trace_square(e: &Eye, start: IVec3, axes: &[usize], equal: bool) -> Option<Hit> {
    let c = center(start);
    let r = (0..3)
        .filter(|a| axes.contains(a))
        .map(|a| Criteria::new(a, e, c, Kind::Nearest))
        .filter(|c| c.in_range())
        .min_by(|a, b| a.eye_sq().total_cmp(&b.eye_sq()))
        .map(|c| c.trace_plane());
    uniform(start, r, equal)
}

/// Wall.traceWall。
fn trace_wall(e: &Eye, start: IVec3, equal: bool) -> Option<Hit> {
    let c = center(start);
    let r = [0, 2]
        .into_iter()
        .map(|a| Criteria::new(a, e, c, Kind::Plain))
        .filter(|c| c.in_range())
        .min_by(|a, b| a.angle().total_cmp(&b.angle()))
        .map(|c| c.trace_plane());
    uniform(start, r, equal)
}

/// Floor.traceFloor。
fn trace_floor(e: &Eye, start: IVec3, equal: bool) -> Option<Hit> {
    let c = Criteria::new(1, e, center(start), Kind::Nearest);
    uniform(start, c.in_range().then(|| c.trace_plane()), equal)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Single,
    Line(usize),
    Plane(usize),
    Cube,
}

/// TraceShape.fromPosition。
fn shape(a: IVec3, b: IVec3) -> Shape {
    let (x, y, z) = (a.x == b.x, a.y == b.y, a.z == b.z);
    if x && y && z {
        Shape::Single
    } else if x && z {
        Shape::Line(1)
    } else if y && z {
        Shape::Line(0)
    } else if x && y {
        Shape::Line(2)
    } else if x {
        Shape::Plane(0)
    } else if y {
        Shape::Plane(1)
    } else if z {
        Shape::Plane(2)
    } else {
        Shape::Cube
    }
}

const AXIS: [&[usize]; 3] = [&[0], &[1], &[2]];

/// Line.traceLineOnPlane（按 PlaneFacing 限制）：在第一、二下定的面上往法向拉。
fn line_on_plane(e: &Eye, p1: IVec3, p2: IVec3, allow: &[usize]) -> Option<Hit> {
    match shape(p1, p2) {
        Shape::Plane(a) if allow.contains(&a) => trace_line(e, p2, AXIS[a]),
        _ => None,
    }
}

/// 第 index 下（从 0 数）落在哪。
pub fn trace(mode: Mode, f: &Features, index: usize, e: &Eye, first: &First, done: &[Hit]) -> Traced {
    use Mode::*;
    if index == 0 {
        return if mode == Disabled { Traced::None } else { trace_single(first) };
    }
    let p = |i: usize| done[i].pos;
    let r = match (mode, index) {
        (Line, 1) => trace_line(e, p(0), f.line_axes()),
        (Wall, 1) => trace_wall(e, p(0), f.equal()),
        (Floor, 1) | (DiagonalWall, 1) | (SlopeFloor, 1) | (Pyramid, 1) | (Cone, 1) => trace_floor(e, p(0), f.equal()),
        (Cuboid, 1) | (Circle, 1) | (Cylinder, 1) => trace_square(e, p(0), f.facing_axes(), f.equal()),
        (Sphere, 1) => match f.plane_facing {
            1 => trace_wall(e, p(0), f.equal()),
            2 => trace_floor(e, p(0), f.equal()),
            _ => trace_square(e, p(0), f.facing_axes(), f.equal()),
        },
        (DiagonalLine, 1) => return trace_single(first),
        (Cuboid, 2) | (Cylinder, 2) | (Sphere, 2) => line_on_plane(e, p(0), p(1), f.facing_axes()),
        (DiagonalWall, 2) | (SlopeFloor, 2) | (Pyramid, 2) | (Cone, 2) => trace_line(e, p(1), &[1]),
        _ => None,
    };
    r.map_or(Traced::None, Traced::Hit)
}

/// 按插入顺序去重的格子集合（Sets.newLinkedHashSet）。
#[derive(Default)]
pub struct Cells {
    pub list: Vec<IVec3>,
    seen: Set<IVec3>,
}

impl Cells {
    pub fn add(&mut self, p: IVec3) {
        if self.seen.insert(p) {
            self.list.push(p);
        }
    }
    fn has(&self, p: IVec3) -> bool {
        self.seen.contains(&p)
    }
}

/// 从 a 走到 b（两头都算），方向跟着 a、b 的大小。
fn span(a: i32, b: i32) -> impl Iterator<Item = i32> {
    let step = if a < b { 1 } else { -1 };
    let n = (b - a).abs();
    (0..=n).map(move |i| a + i * step)
}

fn line_x(s: &mut Cells, x1: i32, x2: i32, y: i32, z: i32) {
    span(x1, x2).for_each(|x| s.add(IVec3::new(x, y, z)));
}
fn line_y(s: &mut Cells, y1: i32, y2: i32, x: i32, z: i32) {
    span(y1, y2).for_each(|y| s.add(IVec3::new(x, y, z)));
}
fn line_z(s: &mut Cells, z1: i32, z2: i32, x: i32, y: i32) {
    span(z1, z2).for_each(|z| s.add(IVec3::new(x, y, z)));
}

fn add_line(s: &mut Cells, a: IVec3, b: IVec3) {
    match shape(a, b) {
        Shape::Single => s.add(a),
        Shape::Line(0) => line_x(s, a.x, b.x, a.y, a.z),
        Shape::Line(1) => line_y(s, a.y, b.y, a.x, a.z),
        Shape::Line(2) => line_z(s, a.z, b.z, a.x, a.y),
        _ => {}
    }
}

fn full_x(s: &mut Cells, x: i32, y1: i32, y2: i32, z1: i32, z2: i32) {
    for z in span(z1, z2) {
        for y in span(y1, y2) {
            s.add(IVec3::new(x, y, z));
        }
    }
}
fn full_y(s: &mut Cells, x1: i32, x2: i32, y: i32, z1: i32, z2: i32) {
    for x in span(x1, x2) {
        for z in span(z1, z2) {
            s.add(IVec3::new(x, y, z));
        }
    }
}
fn full_z(s: &mut Cells, x1: i32, x2: i32, y1: i32, y2: i32, z: i32) {
    for x in span(x1, x2) {
        for y in span(y1, y2) {
            s.add(IVec3::new(x, y, z));
        }
    }
}
fn hollow_x(s: &mut Cells, x: i32, y1: i32, y2: i32, z1: i32, z2: i32) {
    line_z(s, z1, z2, x, y1);
    line_z(s, z1, z2, x, y2);
    line_y(s, y1, y2, x, z1);
    line_y(s, y1, y2, x, z2);
}
fn hollow_y(s: &mut Cells, x1: i32, x2: i32, y: i32, z1: i32, z2: i32) {
    line_x(s, x1, x2, y, z1);
    line_x(s, x1, x2, y, z2);
    line_z(s, z1, z2, x1, y);
    line_z(s, z1, z2, x2, y);
}
fn hollow_z(s: &mut Cells, x1: i32, x2: i32, y1: i32, y2: i32, z: i32) {
    line_x(s, x1, x2, y1, z);
    line_x(s, x1, x2, y2, z);
    line_y(s, y1, y2, x1, z);
    line_y(s, y1, y2, x2, z);
}

/// Square.addFullSquareBlocks / addHollowSquareBlocks（看哪根轴相等）。
fn square(s: &mut Cells, a: IVec3, b: IVec3, hollow: bool) {
    if a.y == b.y {
        if hollow { hollow_y(s, a.x, b.x, a.y, a.z, b.z) } else { full_y(s, a.x, b.x, a.y, a.z, b.z) }
    } else if a.x == b.x {
        if hollow { hollow_x(s, a.x, a.y, b.y, a.z, b.z) } else { full_x(s, a.x, a.y, b.y, a.z, b.z) }
    } else if a.z == b.z {
        if hollow { hollow_z(s, a.x, b.x, a.y, b.y, a.z) } else { full_z(s, a.x, b.x, a.y, b.y, a.z) }
    }
}

/// Square.collectSquareBlocks（Wall、Floor 只认各自的面，别的面不出格子）。
fn plane_blocks(s: &mut Cells, a: IVec3, b: IVec3, hollow: bool, allow: &[usize]) {
    match shape(a, b) {
        Shape::Single | Shape::Line(_) => add_line(s, a, b),
        Shape::Plane(p) if allow.contains(&p) => square(s, a, b, hollow),
        _ => {}
    }
}

fn cube(s: &mut Cells, a: IVec3, b: IVec3, filling: u8) {
    let (x1, x2, y1, y2, z1, z2) = (a.x, b.x, a.y, b.y, a.z, b.z);
    match filling {
        // SKELETON
        2 => {
            line_x(s, x1, x2, y1, z1);
            line_x(s, x1, x2, y1, z2);
            line_x(s, x1, x2, y2, z1);
            line_x(s, x1, x2, y2, z2);
            line_y(s, y1, y2, x1, z1);
            line_y(s, y1, y2, x1, z2);
            line_y(s, y1, y2, x2, z1);
            line_y(s, y1, y2, x2, z2);
            line_z(s, z1, z2, x1, y1);
            line_z(s, z1, z2, x1, y2);
            line_z(s, z1, z2, x2, y1);
            line_z(s, z1, z2, x2, y2);
        }
        // HOLLOW
        1 => {
            full_x(s, x1, y1, y2, z1, z2);
            full_x(s, x2, y1, y2, z1, z2);
            full_z(s, x1, x2, y1, y2, z1);
            full_z(s, x1, x2, y1, y2, z2);
            full_y(s, x1, x2, y1, z1, z2);
            full_y(s, x1, x2, y2, z1, z2);
        }
        _ => {
            for x in span(x1, x2) {
                for z in span(z1, z2) {
                    for y in span(y1, y2) {
                        s.add(IVec3::new(x, y, z));
                    }
                }
            }
        }
    }
}

/// DiagonalLine.getDiagonalLine（半径 0，不掏空）：一段段连起来。
fn diagonal(s: &mut Cells, pts: &[IVec3]) {
    let r = |v: f64| jround(v) as i32;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = (b - a).abs();
        if d.x + d.y + d.z == 0 {
            s.add(a);
            continue;
        }
        let sg = |v: i32| if v > 0 { 1.0 } else { -1.0 };
        let (sx, sy, sz) = (sg(b.x - a.x), sg(b.y - a.y), sg(b.z - a.z));
        let dm = d.x.max(d.y).max(d.z);
        if dm == d.x {
            for k in 0..=d.x {
                let t = |v: i32, sg: f64| k as f64 * v as f64 / d.x as f64 * sg;
                s.add(IVec3::new(a.x + k * sx as i32, r(a.y as f64 + t(d.y, sy)), r(a.z as f64 + t(d.z, sz))));
            }
        } else if dm == d.y {
            for k in 0..=d.y {
                let t = |v: i32, sg: f64| k as f64 * v as f64 / d.y as f64 * sg;
                s.add(IVec3::new(r(a.x as f64 + t(d.x, sx)), a.y + k * sy as i32, r(a.z as f64 + t(d.z, sz))));
            }
        } else {
            for k in 0..=d.z {
                let t = |v: i32, sg: f64| k as f64 * v as f64 / d.z as f64 * sg;
                s.add(IVec3::new(r(a.x as f64 + t(d.x, sx)), r(a.y as f64 + t(d.y, sy)), a.z + k * sz as i32));
            }
        }
    }
}

/// Circle.isPosInCircle。
fn in_circle(cx: f32, cy: f32, rx: f32, ry: f32, x: i32, y: i32, fill: bool) -> bool {
    let (rx, ry) = (rx + 0.5, ry + 0.5);
    let xn = (x as f32 - cx).abs() / rx;
    let yn = (y as f32 - cy).abs() / ry;
    let xn1 = ((x as f32 - cx).abs() + 1.0) / rx;
    let yn1 = ((y as f32 - cy).abs() + 1.0) / ry;
    let l = |a: f32, b: f32| (a as f64) * (a as f64) + (b as f64) * (b as f64);
    if fill { l(xn, yn) < 1.0 } else { l(xn, yn) < 1.0 && (l(xn1, yn) > 1.0 || l(xn, yn1) > 1.0) }
}

/// Circle.collectCircleBlocks。
fn circle(s: &mut Cells, p1: IVec3, p2: IVec3, center_start: bool, fill: bool) {
    let (mut x1, mut y1, mut z1) = (p1.x, p1.y, p1.z);
    let (x2, y2, z2) = (p2.x, p2.y, p2.z);
    let c = |a: i32, b: i32| if center_start { a as f32 } else { a as f32 + (b - a) as f32 / 2.0 };
    let (cx, cy, cz) = (c(x1, x2), c(y1, y2), c(z1, z2));
    if center_start {
        x1 += (x1 - x2) * 2;
        y1 += (y1 - y2) * 2;
        z1 += (z1 - z2) * 2;
    }
    let (rx, ry, rz) = ((x2 as f32 - cx).abs(), (y2 as f32 - cy).abs(), (z2 as f32 - cz).abs());
    match shape(p1, p2) {
        Shape::Single => s.add(IVec3::new(x1, y1, z1)),
        Shape::Line(_) => add_line(s, IVec3::new(x1, y1, z1), p2),
        Shape::Plane(0) => {
            for y in span(y1, y2) {
                for z in span(z1, z2) {
                    if in_circle(cy, cz, ry, rz, y, z, fill) {
                        s.add(IVec3::new(x1, y, z));
                    }
                }
            }
        }
        Shape::Plane(1) => {
            for x in span(x1, x2) {
                for z in span(z1, z2) {
                    if in_circle(cx, cz, rx, rz, x, z, fill) {
                        s.add(IVec3::new(x, y1, z));
                    }
                }
            }
        }
        Shape::Plane(_) => {
            for y in span(y1, y2) {
                for x in span(x1, x2) {
                    if in_circle(cy, cx, ry, rx, y, x, fill) {
                        s.add(IVec3::new(x, y, z1));
                    }
                }
            }
        }
        Shape::Cube => {}
    }
}

/// Sphere.isPosInSphere。
#[allow(clippy::too_many_arguments)]
fn in_sphere(c: [f32; 3], r: [f32; 3], p: IVec3, fill: bool) -> bool {
    let r = r.map(|v| v + 0.5);
    let n = |i: usize, v: i32, k: f32| (((v as f32 - c[i]).abs() + k) / r[i]) as f64;
    let (xn, yn, zn) = (n(0, p.x, 0.0), n(1, p.y, 0.0), n(2, p.z, 0.0));
    let (xn1, yn1, zn1) = (n(0, p.x, 1.0), n(1, p.y, 1.0), n(2, p.z, 1.0));
    let l = |a: f64, b: f64, c: f64| a * a + b * b + c * c;
    if fill { l(xn, yn, zn) < 1.0 } else { l(xn, yn, zn) < 1.0 && (l(xn1, yn, zn) > 1.0 || l(xn, yn1, zn) > 1.0 || l(xn, yn, zn1) > 1.0) }
}

fn sphere(s: &mut Cells, p1: IVec3, p2: IVec3, p3: IVec3, center_start: bool, fill: bool) {
    let mut a = p1;
    if center_start {
        a += (p1 - p2) * 2;
    }
    let lo = a.min(p2).min(p3);
    let hi = a.max(p2).max(p3);
    let c = [(lo.x + hi.x) as f32 / 2.0, (lo.y + hi.y) as f32 / 2.0, (lo.z + hi.z) as f32 / 2.0];
    let r = [(hi.x - lo.x) as f32 / 2.0, (hi.y - lo.y) as f32 / 2.0, (hi.z - lo.z) as f32 / 2.0];
    for x in lo.x..=hi.x {
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                let p = IVec3::new(x, y, z);
                if in_sphere(c, r, p, fill) {
                    s.add(p);
                }
            }
        }
    }
}

/// Pyramid / Cone：一层层往上缩。
fn pyramid(s: &mut Cells, p1: IVec3, p2: IVec3, p3: IVec3, round: bool) {
    let (min_x, max_x, min_z, max_z) = (p1.x.min(p2.x), p1.x.max(p2.x), p1.z.min(p2.z), p1.z.max(p2.z));
    let (rx, rz) = (max_x - min_x, max_z - min_z);
    let (cx, cz) = ((max_x + min_x) / 2, (max_z + min_z) / 2);
    let (y1, y3) = (p1.y, p3.y);
    let (mut rx1, mut rz1) = (rx, rz);
    for y in y1..=y3 {
        if y3 - y1 != 0 {
            rx1 = rx * (y3 - y) / (y3 - y1) / 2;
            rz1 = rz * (y3 - y) / (y3 - y1) / 2;
        }
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let inside = if round { in_circle(cx as f32, cz as f32, rx1 as f32, rz1 as f32, x, z, true) } else { (x - cx).abs() <= rx1 && (z - cz).abs() <= rz1 };
                if inside {
                    s.add(IVec3::new(x, y, z));
                }
            }
        }
    }
}

/// 点了 n 下（n ≥ 1）以后围出的格子。
pub fn collect(mode: Mode, f: &Features, pts: &[IVec3]) -> Cells {
    use Mode::*;
    let mut s = Cells::default();
    let n = pts.len();
    if n == 0 || n > mode.clicks() {
        return s;
    }
    if n == 1 {
        if mode != Disabled {
            s.add(pts[0]);
        }
        return s;
    }
    let (p1, p2) = (pts[0], pts[1]);
    match (mode, n) {
        (Line, 2) => add_line(&mut s, p1, p2),
        (Wall, 2) => plane_blocks(&mut s, p1, p2, f.hollow(), &[0, 2]),
        (Floor, 2) | (Pyramid, 2) => plane_blocks(&mut s, p1, p2, f.hollow(), &[1]),
        (SlopeFloor, 2) => plane_blocks(&mut s, p1, p2, false, &[1]),
        (Cuboid, 2) => square(&mut s, p1, p2, f.cube_filling == 2),
        (Cuboid, 3) => cube(&mut s, p1, pts[2], f.cube_filling),
        (DiagonalLine, 2) | (DiagonalWall, 2) => diagonal(&mut s, pts),
        (DiagonalWall, 3) => {
            let mut line = Cells::default();
            diagonal(&mut line, pts);
            let p3 = pts[2];
            for y in p1.y.min(p3.y)..=p1.y.max(p3.y) {
                for b in &line.list {
                    s.add(IVec3::new(b.x, y, b.z));
                }
            }
        }
        (SlopeFloor, 3) => {
            let p3 = pts[2];
            let (xl, zl) = ((p2.x - p1.x).abs(), (p2.z - p1.z).abs());
            let short = f.raised_edge == 0;
            let along_x = if short { zl <= xl } else { zl > xl };
            let mut line = Cells::default();
            if along_x {
                diagonal(&mut line, &[p1, IVec3::new(p2.x, p3.y, p1.z)]);
                for z in p1.z.min(p2.z)..=p1.z.max(p2.z) {
                    for b in &line.list {
                        s.add(IVec3::new(b.x, b.y, z));
                    }
                }
            } else {
                diagonal(&mut line, &[p1, IVec3::new(p1.x, p3.y, p2.z)]);
                for x in p1.x.min(p2.x)..=p1.x.max(p2.x) {
                    for b in &line.list {
                        s.add(IVec3::new(x, b.y, b.z));
                    }
                }
            }
        }
        (Circle, 2) | (Cylinder, 2) | (Sphere, 2) => circle(&mut s, p1, p2, f.center(), !f.hollow()),
        (Cone, 2) => circle(&mut s, p1, p2, f.center(), true),
        (Cylinder, 3) => {
            let mut c = Cells::default();
            circle(&mut c, p1, p2, f.center(), !f.hollow());
            let p3 = pts[2];
            match shape(p1, p2) {
                Shape::Plane(0) => span(p1.x, p3.x).for_each(|x| c.list.iter().for_each(|b| s.add(IVec3::new(x, b.y, b.z)))),
                Shape::Plane(1) => span(p1.y, p3.y).for_each(|y| c.list.iter().for_each(|b| s.add(IVec3::new(b.x, y, b.z)))),
                Shape::Plane(_) => span(p1.z, p3.z).for_each(|z| c.list.iter().for_each(|b| s.add(IVec3::new(b.x, b.y, z)))),
                _ => {}
            }
        }
        (Sphere, 3) => sphere(&mut s, p1, p2, pts[2], f.center(), !f.hollow()),
        (Pyramid, 3) => pyramid(&mut s, p1, p2, pts[2], false),
        (Cone, 3) => pyramid(&mut s, p1, p2, pts[2], true),
        _ => {}
    }
    s
}

/// BlockStructure.getHollowed（留着给以后的圆顶用不上；测试里检查用）。
#[allow(dead_code)]
fn hollowed(s: &Cells) -> Vec<IVec3> {
    let n = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
    s.list.iter().copied().filter(|&p| n.iter().any(|&d| !s.has(p + d))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eye(from: DVec3, to: DVec3) -> Eye {
        Eye { eye: from, look: (to - from).normalize() }
    }

    #[test]
    fn counts() {
        let f = Features::default();
        let o = IVec3::ZERO;
        assert_eq!(collect(Mode::Line, &f, &[o, IVec3::new(4, 0, 0)]).list.len(), 5);
        assert_eq!(collect(Mode::Floor, &f, &[o, IVec3::new(2, 0, 3)]).list.len(), 12);
        assert_eq!(collect(Mode::Wall, &f, &[o, IVec3::new(2, 0, 3)]).list.len(), 0);
        assert_eq!(collect(Mode::Cuboid, &f, &[o, IVec3::new(2, 0, 2), IVec3::new(2, 2, 2)]).list.len(), 27);
        let hollow = Features { cube_filling: 1, ..f };
        assert_eq!(collect(Mode::Cuboid, &hollow, &[o, IVec3::new(2, 0, 2), IVec3::new(2, 2, 2)]).list.len(), 26);
        let skel = Features { cube_filling: 2, ..f };
        assert_eq!(collect(Mode::Cuboid, &skel, &[o, IVec3::new(2, 0, 2), IVec3::new(2, 2, 2)]).list.len(), 20);
        // 3×3 实心圆：去掉四角
        assert_eq!(collect(Mode::Circle, &f, &[o, IVec3::new(4, 0, 4)]).list.len(), 21);
        assert_eq!(collect(Mode::DiagonalLine, &f, &[o, IVec3::new(4, 2, 0)]).list.len(), 5);
        assert_eq!(collect(Mode::Pyramid, &f, &[o, IVec3::new(4, 0, 4), IVec3::new(4, 2, 4)]).list.len(), 25 + 9 + 1);
        let s = collect(Mode::Sphere, &f, &[o, IVec3::new(4, 0, 4), IVec3::new(4, 4, 4)]);
        assert!(s.list.len() > 30 && s.list.len() < 125);
        let h = collect(Mode::Sphere, &Features { plane_filling: 1, ..f }, &[o, IVec3::new(4, 0, 4), IVec3::new(4, 4, 4)]);
        assert!(h.list.len() < s.list.len());
        assert_eq!(hollowed(&h).len(), h.list.len());
    }

    #[test]
    fn traces() {
        let f = Features::default();
        // 站在 (0.5, 2.62, 0.5) 看向 (5, 1, 0)：地板第二下落在 y = 0 的面上
        let e = eye(DVec3::new(0.5, 2.62, 0.5), DVec3::new(5.5, 0.5, 0.5));
        let h = trace_floor(&e, IVec3::ZERO, false).unwrap();
        assert_eq!(h.pos.y, 0);
        assert!(h.pos.x >= 4 && h.pos.x <= 6, "{:?}", h.pos);
        // 直线：顺着 x 拉
        let l = trace_line(&e, IVec3::ZERO, &[0, 1, 2]).unwrap();
        assert_eq!((l.pos.y, l.pos.z), (0, 0));
        // 等长
        let u = uniform(IVec3::ZERO, Some(Hit { pos: IVec3::new(3, 0, -1), face: IVec3::Y, point: DVec3::ZERO, inside: true }), true).unwrap();
        assert_eq!(u.pos, IVec3::new(3, 0, -3));
        let _ = trace(Mode::Wall, &f, 1, &e, &First { ray: &|| None, replaceable: &|_| false, placing: true, quick: false, bucket: false }, &[Hit { pos: IVec3::ZERO, face: IVec3::Y, point: DVec3::ZERO, inside: false }]);
    }
}
