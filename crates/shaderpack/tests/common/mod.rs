//! 光影包测试的公用件：把翻译出来的 SPIR-V 读回来查（[`read`]），和在 CPU 上跑它的小解释器（[`run`]）。
//! 解释器只支持测试用得到的；遇到别的直接 panic，写明是什么。
#![allow(dead_code)]

use naga::{
    AddressSpace, BinaryOperator as Bin, Binding, Block, BuiltIn, Expression, Function, Handle, ImageClass, Literal,
    MathFunction as Mf, Module, RelationalFunction, SampleLevel, Scalar, ScalarKind, Statement, SwitchValue, Type,
    TypeInner, UnaryOperator,
};
use shaderpack::translate::{FRAME_BINDING, FRAME_SET, TRANSFORM_BINDING, push_layout, transform_layout};
use shaderpack::translate::BlockLayout;
use std::collections::{BTreeMap, HashMap};

// ───────────────────────── 读回来 ─────────────────────────

/// 读回来并校验过的一个阶段。
pub struct Shader {
    pub module: Module,
    pub words: Vec<u32>,
}

/// uniform 块里的一个成员，照 SPIR-V 的装饰。SPIR-V 里多半没有名字，用偏移对。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockMember {
    pub offset: u32,
    pub size: u32,
    /// GLSL 的写法，例如 `ivec2`、`mat4`
    pub ty: String,
}

/// 入口的一个输入或输出，直接照 SPIR-V 的装饰。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Io {
    pub location: u32,
    pub ty: String,
    pub flat: bool,
}

/// 一个图像或采样器。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resource {
    /// `dim`：1、2、3，cube 是 6；`depth` 是不是阴影比较用的
    Image { dim: u32, array: bool, depth: bool },
    Sampler { comparison: bool },
}

/// 用 naga 的 SPIR-V 前端读回来，并校验。
pub fn read(words: &[u32]) -> Shader {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    // 不翻 y：要看原样的输出
    let options =
        naga::front::spv::Options { adjust_coordinate_space: false, strict_capabilities: false, block_ctx_dump_prefix: None };
    let module = naga::front::spv::parse_u8_slice(&bytes, &options).unwrap_or_else(|e| panic!("SPIR-V 读不回来：{e:?}"));
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    let caps = Capabilities::IMMEDIATES | Capabilities::CUBE_ARRAY_TEXTURES | Capabilities::EARLY_DEPTH_TEST;
    if let Err(e) = Validator::new(ValidationFlags::all(), caps).validate(&module) {
        panic!("读回来的模块校验不过：{:?}", e.as_inner());
    }
    assert_eq!(module.entry_points.len(), 1, "一个阶段应该只有一个入口");
    Shader { module, words: words.to_vec() }
}

impl Shader {
    /// 某个绑定上的 uniform 块；没有是 `None`。
    pub fn block(&self, set: u32, binding: u32) -> Option<Vec<BlockMember>> {
        let v = self.module.global_variables.iter().find(|(_, v)| {
            v.space == AddressSpace::Uniform && v.binding.is_some_and(|b| b.group == set && b.binding == binding)
        })?;
        Some(self.members(v.1.ty))
    }

    /// push constant 块。
    pub fn push_block(&self) -> Option<Vec<BlockMember>> {
        let v = self.module.global_variables.iter().find(|(_, v)| v.space == AddressSpace::Immediate)?;
        Some(self.members(v.1.ty))
    }

    /// 全部 uniform 块的 (set, binding)。
    pub fn block_bindings(&self) -> Vec<(u32, u32)> {
        let mut v: Vec<_> = self
            .module
            .global_variables
            .iter()
            .filter(|(_, v)| v.space == AddressSpace::Uniform)
            .map(|(_, v)| v.binding.map(|b| (b.group, b.binding)).expect("uniform 块没有绑定"))
            .collect();
        v.sort();
        v
    }

    fn members(&self, ty: Handle<Type>) -> Vec<BlockMember> {
        let TypeInner::Struct { members, .. } = &self.module.types[ty].inner else { panic!("uniform 块不是结构体") };
        // naga 输出时在块外面再包一层只有一个成员的结构体，内存布局不变
        if let [m] = &members[..]
            && matches!(self.module.types[m.ty].inner, TypeInner::Struct { .. })
        {
            assert_eq!(m.offset, 0);
            return self.members(m.ty);
        }
        let member = |m: &naga::StructMember| BlockMember {
            offset: m.offset,
            size: size_of(&self.module, m.ty),
            ty: type_name(&self.module, m.ty),
        };
        members.iter().map(member).collect()
    }

    /// 全部图像和采样器，键是 (set, binding)。
    pub fn resources(&self) -> BTreeMap<(u32, u32), Resource> {
        let mut out = BTreeMap::new();
        for (_, v) in self.module.global_variables.iter().filter(|(_, v)| v.space == AddressSpace::Handle) {
            let b = v.binding.expect("图像或采样器没有绑定");
            let r = match self.module.types[v.ty].inner {
                TypeInner::Image { dim, arrayed, class } => Resource::Image {
                    dim: match dim {
                        naga::ImageDimension::D1 => 1,
                        naga::ImageDimension::D2 => 2,
                        naga::ImageDimension::D3 => 3,
                        naga::ImageDimension::Cube => 6,
                    },
                    array: arrayed,
                    depth: matches!(class, ImageClass::Depth { .. }),
                },
                TypeInner::Sampler { comparison } => Resource::Sampler { comparison },
                ref t => panic!("不认识的资源 {t:?}"),
            };
            assert!(out.insert((b.group, b.binding), r).is_none(), "绑定 {}/{} 重复", b.group, b.binding);
        }
        out
    }

    /// 入口带 location 的输入，按位置排。
    pub fn inputs(&self) -> Vec<Io> {
        interface(&self.words, 1)
    }

    /// 入口带 location 的输出，按位置排。
    pub fn outputs(&self) -> Vec<Io> {
        interface(&self.words, 3)
    }
}

/// 直接按 SPIR-V 规范读 OpDecorate：naga 的前端会给没写插值方式的补默认值，看不出原来有没有 `Flat`。
/// `storage`：1 是 Input，3 是 Output。不带 Location 的（内置量）不列。
fn interface(words: &[u32], storage: u32) -> Vec<Io> {
    #[derive(Clone)]
    enum Ty {
        Name(String),
        Vector(u32, u32),
        Pointer(u32),
        Other(u32),
    }
    let mut types: HashMap<u32, Ty> = HashMap::new();
    let mut decorations: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
    let mut vars: Vec<(u32, u32)> = vec![];
    let mut i = 5;
    while i < words.len() {
        let (len, op) = ((words[i] >> 16) as usize, words[i] & 0xffff);
        assert!(len > 0 && i + len <= words.len(), "SPIR-V 指令长度不对");
        let w = &words[i..i + len];
        match op {
            20 => drop(types.insert(w[1], Ty::Name("bool".into()))),
            21 => drop(types.insert(w[1], Ty::Name(if w[3] == 1 { "int" } else { "uint" }.into()))),
            22 => drop(types.insert(w[1], Ty::Name("float".into()))),
            23 => drop(types.insert(w[1], Ty::Vector(w[2], w[3]))),
            // 矩阵、数组、结构体
            24 | 28 | 30 => drop(types.insert(w[1], Ty::Other(op))),
            32 => drop(types.insert(w[1], Ty::Pointer(w[3]))),
            59 if w[3] == storage => vars.push((w[1], w[2])),
            71 => decorations.entry(w[1]).or_default().push((w[2], w.get(3).copied().unwrap_or(0))),
            _ => {}
        }
        i += len;
    }
    let mut out = vec![];
    for (ptr, id) in vars {
        let dec = decorations.get(&id).cloned().unwrap_or_default();
        let Some(&(_, location)) = dec.iter().find(|d| d.0 == 30) else { continue };
        let Some(Ty::Pointer(ty)) = types.get(&ptr) else { panic!("接口变量的类型不是指针") };
        let ty = match &types[ty] {
            Ty::Name(n) => n.clone(),
            Ty::Vector(c, n) => match &types[c] {
                Ty::Name(s) if s == "float" => format!("vec{n}"),
                Ty::Name(s) if s == "int" => format!("ivec{n}"),
                Ty::Name(s) if s == "uint" => format!("uvec{n}"),
                _ => panic!("接口里有不认识的向量"),
            },
            Ty::Other(op) => panic!("位置 {location} 不是标量或向量（类型指令 {op}）：矩阵和数组应该拆开"),
            Ty::Pointer(_) => panic!("接口变量是指针的指针"),
        };
        out.push(Io { location, ty, flat: dec.iter().any(|d| d.0 == 14) });
    }
    out.sort_by_key(|v| v.location);
    out
}

/// GLSL 的类型名。
pub fn type_name(m: &Module, ty: Handle<Type>) -> String {
    let prefix = |s: Scalar| match s.kind {
        ScalarKind::Float => "",
        ScalarKind::Sint => "i",
        ScalarKind::Uint => "u",
        ScalarKind::Bool => "b",
        k => panic!("不认识的标量 {k:?}"),
    };
    match m.types[ty].inner {
        TypeInner::Scalar(s) => match s.kind {
            ScalarKind::Float => "float",
            ScalarKind::Sint => "int",
            ScalarKind::Uint => "uint",
            ScalarKind::Bool => "bool",
            k => panic!("不认识的标量 {k:?}"),
        }
        .into(),
        TypeInner::Vector { size, scalar } => format!("{}vec{}", prefix(scalar), size as u8),
        TypeInner::Matrix { columns, rows, .. } if columns == rows => format!("mat{}", columns as u8),
        TypeInner::Matrix { columns, rows, .. } => format!("mat{}x{}", columns as u8, rows as u8),
        TypeInner::Array { base, size, .. } => format!("{}[{}]", type_name(m, base), array_len(size)),
        ref t => panic!("没有 GLSL 名字的类型 {t:?}"),
    }
}

fn array_len(size: naga::ArraySize) -> usize {
    match size {
        naga::ArraySize::Constant(n) => n.get() as usize,
        s => panic!("解释器不支持长度不定的数组 {s:?}"),
    }
}

fn size_of(m: &Module, ty: Handle<Type>) -> u32 {
    match m.types[ty].inner {
        TypeInner::Scalar(s) => s.width as u32,
        TypeInner::Vector { size, scalar } => size as u32 * scalar.width as u32,
        // 两行的矩阵在 naga 里一列 8 字节，三、四行的 16
        TypeInner::Matrix { columns, rows, .. } => columns as u32 * if rows as u32 == 2 { 8 } else { 16 },
        TypeInner::Array { size, stride, .. } => stride * array_len(size) as u32,
        TypeInner::Struct { span, .. } => span,
        ref t => panic!("没有大小的类型 {t:?}"),
    }
}

// ───────────────────────── 解释器 ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    F(f32),
    I(i32),
    U(u32),
    B(bool),
    Vec(Vec<Value>),
    /// 按列
    Mat(Vec<Value>),
    /// 数组、结构体
    Agg(Vec<Value>),
    Ptr(Root, Vec<usize>),
    /// 图像：绑定号、是不是深度比较用的、取出来的标量种类
    Image(u32, bool, ScalarKind),
    Sampler(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Root {
    Global(usize),
    /// 第几层调用、第几个局部变量
    Local(usize, usize),
}

impl Value {
    /// 摊平成一串数；布尔是 0、1。
    pub fn flat(&self) -> Vec<f64> {
        match self {
            Value::F(v) => vec![*v as f64],
            Value::I(v) => vec![*v as f64],
            Value::U(v) => vec![*v as f64],
            Value::B(v) => vec![*v as u8 as f64],
            Value::Vec(v) | Value::Mat(v) | Value::Agg(v) => v.iter().flat_map(|x| x.flat()).collect(),
            v => panic!("{v:?} 不是数"),
        }
    }

    fn items(&self) -> &[Value] {
        match self {
            Value::Vec(v) | Value::Mat(v) | Value::Agg(v) => v,
            v => panic!("{v:?} 没有分量"),
        }
    }

    fn f(&self) -> f32 {
        match self {
            Value::F(v) => *v,
            v => panic!("要 float，拿到 {v:?}"),
        }
    }

    fn b(&self) -> bool {
        match self {
            Value::B(v) => *v,
            v => panic!("要 bool，拿到 {v:?}"),
        }
    }

    fn int(&self) -> i64 {
        match self {
            Value::I(v) => *v as i64,
            Value::U(v) => *v as i64,
            v => panic!("要整数，拿到 {v:?}"),
        }
    }

    fn fs(&self) -> Vec<f32> {
        match self {
            Value::F(v) => vec![*v],
            v => v.items().iter().map(|x| x.f()).collect(),
        }
    }
}

fn vecf(v: impl IntoIterator<Item = f32>) -> Value {
    Value::Vec(v.into_iter().map(Value::F).collect())
}

/// 一次取样。
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// set 1 里图像的绑定号
    pub binding: u32,
    /// 配的采样器的绑定号；`texelFetch` 没有
    pub sampler: Option<u32>,
    pub coord: Vec<f32>,
    pub array: Option<i64>,
    /// 写明的 mip 级；自动算的是 `None`
    pub level: Option<f32>,
    pub offset: Option<Vec<f64>>,
    pub gather: Option<u32>,
    pub depth_ref: Option<f32>,
}

/// 着色器外面的东西。
pub struct Host<'a> {
    pub frame: &'a BlockLayout,
    /// 每帧块、变换块、push constant 的成员，按名字；矩阵按列摊平。没给的是 [`POISON`]
    pub values: &'a BTreeMap<String, Vec<f64>>,
    pub sample: &'a dyn Fn(&Sample) -> [f32; 4],
    /// `textureSize` 的结果
    pub image_size: [u32; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// 位置 → 摊平的数
    pub locations: BTreeMap<u32, Vec<f64>>,
    /// 片元的 `gl_FragCoord`，Vulkan 给的原样
    pub frag_coord: [f64; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Outputs {
    pub locations: BTreeMap<u32, Value>,
    pub position: Option<[f32; 4]>,
    pub frag_depth: Option<f32>,
    pub discarded: bool,
}

/// 没给初值的变量、测试没给的 uniform 里放的数：读到了结果就不对，藏不住。
pub const POISON: f64 = 12345.0;

/// 语句的上限，防死循环。
const MAX_STEPS: u64 = 5_000_000;

/// 跑入口函数。
pub fn run(shader: &Shader, inputs: &Inputs, host: &Host) -> Outputs {
    let m = &shader.module;
    let entry = &m.entry_points[0].function;
    let mut it = Interp { m, host, globals: vec![], frames: vec![], steps: 0 };
    for (_, v) in m.global_variables.iter() {
        let value = match v.space {
            AddressSpace::Handle => {
                let b = v.binding.expect("资源没有绑定").binding;
                match m.types[v.ty].inner {
                    TypeInner::Image { class: ImageClass::Depth { .. }, .. } => Value::Image(b, true, ScalarKind::Float),
                    TypeInner::Image { class: ImageClass::Sampled { kind, .. }, .. } => Value::Image(b, false, kind),
                    TypeInner::Sampler { .. } => Value::Sampler(b),
                    ref t => panic!("解释器不支持的资源 {t:?}"),
                }
            }
            AddressSpace::Uniform => {
                let b = v.binding.expect("uniform 块没有绑定");
                assert_eq!(b.group, FRAME_SET, "uniform 块在 set {}", b.group);
                match b.binding {
                    FRAME_BINDING => block_value(m, v.ty, host.frame, host.values),
                    TRANSFORM_BINDING => block_value(m, v.ty, &transform_layout(), host.values),
                    n => panic!("不认识的 uniform 块绑定 {n}"),
                }
            }
            AddressSpace::Immediate => block_value(m, v.ty, &push_layout(), host.values),
            AddressSpace::Private => match v.init {
                Some(h) => constant(m, h),
                None => poison(m, v.ty),
            },
            s => panic!("解释器不支持的地址空间 {s:?}"),
        };
        it.globals.push(value);
    }

    let input = |ty: Handle<Type>, binding: &Option<Binding>| -> Value {
        let data = match binding.as_ref().expect("入口的输入没有绑定") {
            Binding::Location { location, .. } => {
                inputs.locations.get(location).unwrap_or_else(|| panic!("位置 {location} 的输入没有给")).clone()
            }
            Binding::BuiltIn(BuiltIn::Position { .. }) => inputs.frag_coord.to_vec(),
            Binding::BuiltIn(BuiltIn::VertexIndex | BuiltIn::InstanceIndex) => vec![0.0],
            Binding::BuiltIn(BuiltIn::FrontFacing) => vec![1.0],
            Binding::BuiltIn(b) => panic!("解释器不支持的内置输入 {b:?}"),
        };
        fill(m, ty, &mut data.into_iter())
    };
    let mut args = vec![];
    for a in &entry.arguments {
        args.push(match (&a.binding, &m.types[a.ty].inner) {
            (None, TypeInner::Struct { members, .. }) => {
                Value::Agg(members.iter().map(|x| input(x.ty, &x.binding)).collect())
            }
            (b, _) => input(a.ty, b),
        });
    }

    let mut out = Outputs::default();
    let ret = match it.call(entry, args) {
        Ret::Kill => {
            out.discarded = true;
            return out;
        }
        Ret::Value(v) => v,
    };
    let (Some(ret), Some(result)) = (ret, &entry.result) else { return out };
    let mut put = |binding: &Option<Binding>, v: &Value| match binding {
        Some(Binding::Location { location, .. }) => {
            assert!(out.locations.insert(*location, v.clone()).is_none(), "输出位置 {location} 重复");
        }
        Some(Binding::BuiltIn(BuiltIn::Position { .. })) => out.position = Some(v.fs().try_into().unwrap()),
        Some(Binding::BuiltIn(BuiltIn::FragDepth)) => out.frag_depth = Some(v.f()),
        Some(Binding::BuiltIn(BuiltIn::PointSize)) | None => {}
        Some(b) => panic!("解释器不支持的输出 {b:?}"),
    };
    match (&result.binding, &m.types[result.ty].inner) {
        (None, TypeInner::Struct { members, .. }) => {
            for (x, v) in members.iter().zip(ret.items()) {
                put(&x.binding, v);
            }
        }
        (b, _) => put(b, &ret),
    }
    out
}

/// 按类型的形状从一串数里拿。
fn fill(m: &Module, ty: Handle<Type>, data: &mut dyn Iterator<Item = f64>) -> Value {
    let mut scalar = |s: Scalar| {
        let v = data.next().expect("给的数不够");
        match s.kind {
            ScalarKind::Float => Value::F(v as f32),
            ScalarKind::Sint => Value::I(v as i32),
            ScalarKind::Uint => Value::U(v as u32),
            ScalarKind::Bool => Value::B(v != 0.0),
            k => panic!("解释器不支持的标量 {k:?}"),
        }
    };
    match m.types[ty].inner {
        TypeInner::Scalar(s) => scalar(s),
        TypeInner::Vector { size, scalar: s } => Value::Vec((0..size as u8).map(|_| scalar(s)).collect()),
        TypeInner::Matrix { columns, rows, scalar: s } => {
            Value::Mat((0..columns as u8).map(|_| Value::Vec((0..rows as u8).map(|_| scalar(s)).collect())).collect())
        }
        TypeInner::Array { base, size, .. } => Value::Agg((0..array_len(size)).map(|_| fill(m, base, data)).collect()),
        TypeInner::Struct { ref members, .. } => Value::Agg(members.iter().map(|x| fill(m, x.ty, data)).collect()),
        ref t => panic!("解释器不支持的类型 {t:?}"),
    }
}

fn poison(m: &Module, ty: Handle<Type>) -> Value {
    fill(m, ty, &mut std::iter::repeat(POISON))
}

fn block_value(m: &Module, ty: Handle<Type>, layout: &BlockLayout, values: &BTreeMap<String, Vec<f64>>) -> Value {
    let TypeInner::Struct { members, .. } = &m.types[ty].inner else { panic!("uniform 块不是结构体") };
    // 外面包的那一层，见 `Shader::members`
    if let [x] = &members[..]
        && matches!(m.types[x.ty].inner, TypeInner::Struct { .. })
    {
        return Value::Agg(vec![block_value(m, x.ty, layout, values)]);
    }
    let member = |x: &naga::StructMember| {
        let Some(l) = layout.members.iter().find(|l| l.offset == x.offset) else {
            panic!("SPIR-V 的块在偏移 {} 有成员，布局里没有", x.offset)
        };
        match values.get(&l.name) {
            Some(v) => fill(m, x.ty, &mut v.iter().copied()),
            None => poison(m, x.ty),
        }
    };
    Value::Agg(members.iter().map(member).collect())
}

/// 模块级的常量表达式。
fn constant(m: &Module, h: Handle<Expression>) -> Value {
    pure(m, &m.global_expressions[h], &|h| constant(m, h))
}

enum Flow {
    Next,
    Break,
    Continue,
    Return(Option<Value>),
    Kill,
}

enum Ret {
    Value(Option<Value>),
    Kill,
}

struct Interp<'a> {
    m: &'a Module,
    host: &'a Host<'a>,
    globals: Vec<Value>,
    frames: Vec<Vec<Value>>,
    steps: u64,
}

/// 一次函数调用。
struct Frame<'a> {
    f: &'a Function,
    args: Vec<Value>,
    /// `Emit` 过的表达式的值
    cache: HashMap<Handle<Expression>, Value>,
    depth: usize,
}

impl<'a> Interp<'a> {
    fn call(&mut self, f: &'a Function, args: Vec<Value>) -> Ret {
        let mut frame = Frame { f, args, cache: HashMap::new(), depth: self.frames.len() };
        assert!(frame.depth < 200, "调用太深");
        let locals = f.local_variables.iter().map(|(_, v)| match v.init {
            Some(h) => self.eval(&frame, h),
            None => poison(self.m, v.ty),
        });
        let locals = locals.collect();
        self.frames.push(locals);
        let flow = self.block(&mut frame, &f.body);
        self.frames.pop();
        match flow {
            Flow::Next => Ret::Value(None),
            Flow::Return(v) => Ret::Value(v),
            Flow::Kill => Ret::Kill,
            Flow::Break | Flow::Continue => panic!("break、continue 跑到了函数外面"),
        }
    }

    fn block(&mut self, fr: &mut Frame<'a>, b: &'a Block) -> Flow {
        for s in b {
            self.steps += 1;
            assert!(self.steps < MAX_STEPS, "跑了 {MAX_STEPS} 条语句还没完，可能是死循环");
            let flow = match s {
                Statement::Emit(range) => {
                    for h in range.clone() {
                        let v = self.compute(fr, h);
                        fr.cache.insert(h, v);
                    }
                    Flow::Next
                }
                Statement::Block(b) => self.block(fr, b),
                Statement::If { condition, accept, reject } => {
                    if self.eval(fr, *condition).b() { self.block(fr, accept) } else { self.block(fr, reject) }
                }
                Statement::Switch { selector, cases } => {
                    let v = self.eval(fr, *selector);
                    let hit = |c: &naga::SwitchCase| match c.value {
                        SwitchValue::I32(n) => v.int() == n as i64,
                        SwitchValue::U32(n) => v.int() == n as i64,
                        SwitchValue::Default => false,
                    };
                    let start = cases
                        .iter()
                        .position(hit)
                        .or_else(|| cases.iter().position(|c| c.value == SwitchValue::Default))
                        .expect("switch 没有 default");
                    let mut flow = Flow::Next;
                    for c in &cases[start..] {
                        flow = self.block(fr, &c.body);
                        if !matches!(flow, Flow::Next) || !c.fall_through {
                            break;
                        }
                    }
                    if matches!(flow, Flow::Break) { Flow::Next } else { flow }
                }
                Statement::Loop { body, continuing, break_if } => loop {
                    // 空的循环体也要算步数
                    self.steps += 1;
                    assert!(self.steps < MAX_STEPS, "死循环");
                    match self.block(fr, body) {
                        Flow::Next | Flow::Continue => {}
                        Flow::Break => break Flow::Next,
                        other => break other,
                    }
                    match self.block(fr, continuing) {
                        Flow::Next => {}
                        Flow::Break => break Flow::Next,
                        _ => panic!("continuing 块里有不该有的跳转"),
                    }
                    if break_if.is_some_and(|h| self.eval(fr, h).b()) {
                        break Flow::Next;
                    }
                },
                Statement::Break => Flow::Break,
                Statement::Continue => Flow::Continue,
                Statement::Return { value } => Flow::Return(value.map(|h| self.eval(fr, h))),
                Statement::Kill => Flow::Kill,
                Statement::Store { pointer, value } => {
                    let v = self.eval(fr, *value);
                    let Value::Ptr(root, path) = self.eval(fr, *pointer) else { panic!("存到了不是指针的地方") };
                    let mut slot = match root {
                        Root::Global(i) => &mut self.globals[i],
                        Root::Local(d, i) => &mut self.frames[d][i],
                    };
                    for i in path {
                        slot = match slot {
                            Value::Vec(v) | Value::Mat(v) | Value::Agg(v) => {
                                let n = v.len();
                                v.get_mut(i).unwrap_or_else(|| panic!("写越界：下标 {i}，长度 {n}"))
                            }
                            v => panic!("{v:?} 没有分量"),
                        };
                    }
                    *slot = v;
                    Flow::Next
                }
                Statement::Call { function, arguments, result } => {
                    let args = arguments.iter().map(|h| self.eval(fr, *h)).collect();
                    let m = self.m;
                    match self.call(&m.functions[*function], args) {
                        Ret::Kill => Flow::Kill,
                        Ret::Value(v) => {
                            if let Some(h) = result {
                                fr.cache.insert(*h, v.expect("函数没有返回值"));
                            }
                            Flow::Next
                        }
                    }
                }
                s => panic!("解释器不支持的语句 {s:?}"),
            };
            if !matches!(flow, Flow::Next) {
                return flow;
            }
        }
        Flow::Next
    }

    fn eval(&self, fr: &Frame, h: Handle<Expression>) -> Value {
        if let Some(v) = fr.cache.get(&h) {
            return v.clone();
        }
        match &fr.f.expressions[h] {
            Expression::FunctionArgument(i) => fr.args[*i as usize].clone(),
            Expression::GlobalVariable(g) => match self.m.global_variables[*g].space {
                AddressSpace::Handle => self.globals[g.index()].clone(),
                _ => Value::Ptr(Root::Global(g.index()), vec![]),
            },
            Expression::LocalVariable(l) => Value::Ptr(Root::Local(fr.depth, l.index()), vec![]),
            e @ (Expression::Load { .. }
            | Expression::ImageSample { .. }
            | Expression::ImageLoad { .. }
            | Expression::CallResult(_)) => panic!("{e:?} 还没有算过就用了"),
            // 局部变量的初值不经过 Emit；其余的没有副作用，现算一样
            _ => self.compute(fr, h),
        }
    }

    fn compute(&self, fr: &Frame, h: Handle<Expression>) -> Value {
        let get = |h: Handle<Expression>| self.eval(fr, h);
        match &fr.f.expressions[h] {
            Expression::Load { pointer } => {
                let Value::Ptr(root, path) = get(*pointer) else { panic!("从不是指针的地方读") };
                let mut slot = match root {
                    Root::Global(i) => &self.globals[i],
                    Root::Local(d, i) => &self.frames[d][i],
                };
                for i in path {
                    let items = slot.items();
                    slot = items.get(i).unwrap_or_else(|| panic!("读越界：下标 {i}，长度 {}", items.len()));
                }
                slot.clone()
            }
            Expression::ImageSample { image, sampler, gather, coordinate, array_index, offset, level, depth_ref, .. } => {
                let Value::Sampler(s) = get(*sampler) else { panic!("取样用的不是采样器") };
                self.sample(
                    get(*image),
                    Sample {
                        binding: 0,
                        sampler: Some(s),
                        coord: get(*coordinate).fs(),
                        array: array_index.map(|h| get(h).int()),
                        level: match level {
                            SampleLevel::Zero => Some(0.0),
                            SampleLevel::Exact(h) => Some(match get(*h) {
                                Value::F(v) => v,
                                v => v.int() as f32,
                            }),
                            _ => None,
                        },
                        offset: offset.map(|h| get(h).flat()),
                        gather: gather.map(|c| c as u32),
                        depth_ref: depth_ref.map(|h| get(h).f()),
                    },
                )
            }
            Expression::ImageLoad { image, coordinate, array_index, level, .. } => self.sample(
                get(*image),
                Sample {
                    binding: 0,
                    sampler: None,
                    coord: get(*coordinate).flat().into_iter().map(|v| v as f32).collect(),
                    array: array_index.map(|h| get(h).int()),
                    level: level.map(|h| get(h).int() as f32),
                    offset: None,
                    gather: None,
                    depth_ref: None,
                },
            ),
            Expression::ImageQuery { image, query: naga::ImageQuery::Size { .. } } => {
                let Expression::GlobalVariable(g) = fr.f.expressions[*image] else {
                    panic!("解释器只支持对全局的贴图取 textureSize")
                };
                let TypeInner::Image { dim, .. } = self.m.types[self.m.global_variables[g].ty].inner else { unreachable!() };
                let n = match dim {
                    naga::ImageDimension::D1 => return Value::U(self.host.image_size[0]),
                    naga::ImageDimension::D3 => 3,
                    _ => 2,
                };
                Value::Vec(self.host.image_size[..n].iter().map(|&v| Value::U(v)).collect())
            }
            e => pure(self.m, e, &get),
        }
    }

    fn sample(&self, image: Value, mut s: Sample) -> Value {
        let Value::Image(binding, depth, kind) = image else { panic!("取样的不是图像") };
        s.binding = binding;
        let gather = s.gather.is_some();
        let v = (self.host.sample)(&s);
        if depth && !gather {
            return Value::F(v[0]);
        }
        Value::Vec(v.iter().map(|&v| cast(&Value::F(v), kind)).collect())
    }
}

/// 逐分量算；标量和向量、矩阵混用时标量铺开。
fn each(args: &[Value], f: &dyn Fn(&[Value]) -> Value) -> Value {
    let Some(shape) = args.iter().find(|a| matches!(a, Value::Vec(_) | Value::Mat(_))) else { return f(args) };
    let items = (0..shape.items().len())
        .map(|i| {
            let part: Vec<Value> = args
                .iter()
                .map(|a| match a {
                    Value::Vec(v) | Value::Mat(v) => v.get(i).expect("向量长度不一致").clone(),
                    a => a.clone(),
                })
                .collect();
            each(&part, f)
        })
        .collect();
    if matches!(shape, Value::Mat(_)) { Value::Mat(items) } else { Value::Vec(items) }
}

fn cast(v: &Value, kind: ScalarKind) -> Value {
    match kind {
        ScalarKind::Float => Value::F(match v {
            Value::F(v) => *v,
            Value::I(v) => *v as f32,
            Value::U(v) => *v as f32,
            Value::B(v) => *v as u8 as f32,
            v => panic!("转不了 {v:?}"),
        }),
        ScalarKind::Sint => Value::I(match v {
            Value::F(v) => *v as i32,
            Value::I(v) => *v,
            Value::U(v) => *v as i32,
            Value::B(v) => *v as i32,
            v => panic!("转不了 {v:?}"),
        }),
        ScalarKind::Uint => Value::U(match v {
            Value::F(v) => *v as u32,
            Value::I(v) => *v as u32,
            Value::U(v) => *v,
            Value::B(v) => *v as u32,
            v => panic!("转不了 {v:?}"),
        }),
        ScalarKind::Bool => Value::B(match v {
            Value::F(v) => *v != 0.0,
            Value::I(v) => *v != 0,
            Value::U(v) => *v != 0,
            Value::B(v) => *v,
            v => panic!("转不了 {v:?}"),
        }),
        k => panic!("解释器不支持转成 {k:?}"),
    }
}

fn index(base: Value, i: usize) -> Value {
    match base {
        Value::Ptr(root, mut path) => {
            path.push(i);
            Value::Ptr(root, path)
        }
        v => {
            let items = v.items();
            items.get(i).unwrap_or_else(|| panic!("下标越界：{i}，长度 {}", items.len())).clone()
        }
    }
}

/// 不碰内存、不取样的表达式。
fn pure(m: &Module, e: &Expression, get: &dyn Fn(Handle<Expression>) -> Value) -> Value {
    match e {
        Expression::Literal(l) => match *l {
            Literal::F32(v) => Value::F(v),
            Literal::I32(v) => Value::I(v),
            Literal::U32(v) => Value::U(v),
            Literal::Bool(v) => Value::B(v),
            l => panic!("解释器不支持的字面量 {l:?}"),
        },
        Expression::Constant(c) => constant(m, m.constants[*c].init),
        Expression::ZeroValue(ty) => fill(m, *ty, &mut std::iter::repeat(0.0)),
        Expression::Compose { ty, components } => {
            let parts = components.iter().map(|h| get(*h));
            match m.types[*ty].inner {
                TypeInner::Vector { .. } => Value::Vec(
                    parts
                        .flat_map(|p| match p {
                            Value::Vec(v) => v,
                            v => vec![v],
                        })
                        .collect(),
                ),
                TypeInner::Matrix { .. } => Value::Mat(parts.collect()),
                TypeInner::Array { .. } | TypeInner::Struct { .. } => Value::Agg(parts.collect()),
                ref t => panic!("解释器不会拼 {t:?}"),
            }
        }
        Expression::Access { base, index: i } => {
            let i = get(*i).int();
            index(get(*base), usize::try_from(i).unwrap_or_else(|_| panic!("下标是负的：{i}")))
        }
        Expression::AccessIndex { base, index: i } => index(get(*base), *i as usize),
        Expression::Splat { size, value } => Value::Vec(vec![get(*value); *size as usize]),
        Expression::Swizzle { size, vector, pattern } => {
            let v = get(*vector);
            Value::Vec(pattern[..*size as usize].iter().map(|&c| v.items()[c as usize].clone()).collect())
        }
        Expression::Unary { op, expr } => each(&[get(*expr)], &|a| match (op, &a[0]) {
            (UnaryOperator::Negate, Value::F(v)) => Value::F(-v),
            (UnaryOperator::Negate, Value::I(v)) => Value::I(v.wrapping_neg()),
            (UnaryOperator::LogicalNot, Value::B(v)) => Value::B(!v),
            (UnaryOperator::BitwiseNot, Value::I(v)) => Value::I(!v),
            (UnaryOperator::BitwiseNot, Value::U(v)) => Value::U(!v),
            (op, v) => panic!("解释器不支持 {op:?} {v:?}"),
        }),
        Expression::Binary { op, left, right } => binary(*op, get(*left), get(*right)),
        Expression::Select { condition, accept, reject } => match get(*condition) {
            Value::B(c) => get(if c { *accept } else { *reject }),
            c => each(&[c, get(*accept), get(*reject)], &|a| if a[0].b() { a[1].clone() } else { a[2].clone() }),
        },
        Expression::Relational { fun, argument } => {
            let v = get(*argument);
            match fun {
                RelationalFunction::All => Value::B(v.items().iter().all(|x| x.b())),
                RelationalFunction::Any => Value::B(v.items().iter().any(|x| x.b())),
                RelationalFunction::IsNan => each(&[v], &|a| Value::B(a[0].f().is_nan())),
                RelationalFunction::IsInf => each(&[v], &|a| Value::B(a[0].f().is_infinite())),
            }
        }
        Expression::Math { fun, arg, arg1, arg2, arg3 } => {
            let mut args = vec![get(*arg)];
            args.extend([arg1, arg2, arg3].into_iter().flatten().map(|h| get(*h)));
            math(*fun, &args)
        }
        Expression::As { expr, target } => {
            assert!(target.width == 4 || target.kind == ScalarKind::Bool, "解释器只支持 32 位的数");
            each(&[get(*expr)], &|a| cast(&a[0], target.kind))
        }
        Expression::Bitcast { expr, ty } => {
            let kind = match m.types[*ty].inner {
                TypeInner::Scalar(s) | TypeInner::Vector { scalar: s, .. } => s.kind,
                ref t => panic!("解释器不会按位转成 {t:?}"),
            };
            each(&[get(*expr)], &|a| {
                let bits = match a[0] {
                    Value::F(v) => v.to_bits(),
                    Value::I(v) => v as u32,
                    Value::U(v) => v,
                    ref v => panic!("解释器不会按位转 {v:?}"),
                };
                match kind {
                    ScalarKind::Float => Value::F(f32::from_bits(bits)),
                    ScalarKind::Sint => Value::I(bits as i32),
                    ScalarKind::Uint => Value::U(bits),
                    k => panic!("解释器不会按位转成 {k:?}"),
                }
            })
        }
        e => panic!("解释器不支持的表达式 {e:?}"),
    }
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "点乘两边长度不同");
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn mat_vec(m: &[Value], v: &[f32]) -> Value {
    assert_eq!(m.len(), v.len(), "矩阵乘向量，长度不对");
    let rows = m[0].items().len();
    vecf((0..rows).map(|r| m.iter().zip(v).map(|(c, v)| c.items()[r].f() * v).sum::<f32>()))
}

fn binary(op: Bin, a: Value, b: Value) -> Value {
    if op == Bin::Multiply {
        match (&a, &b) {
            (Value::Mat(a), Value::Mat(b)) => return Value::Mat(b.iter().map(|c| mat_vec(a, &c.fs())).collect()),
            (Value::Mat(a), Value::Vec(_)) => return mat_vec(a, &b.fs()),
            (Value::Vec(_), Value::Mat(b)) => return vecf(b.iter().map(|c| dot(&a.fs(), &c.fs())).collect::<Vec<_>>()),
            _ => {}
        }
    }
    each(&[a, b], &|v| binary_scalar(op, &v[0], &v[1]))
}

fn binary_scalar(op: Bin, a: &Value, b: &Value) -> Value {
    use Value::{B, F, I, U};
    let order = match (a, b) {
        (F(a), F(b)) => a.partial_cmp(b),
        (I(a), I(b)) => Some(a.cmp(b)),
        (U(a), U(b)) => Some(a.cmp(b)),
        (B(a), B(b)) => Some(a.cmp(b)),
        _ => None,
    };
    let shift = |n: &Value| n.int() as u32;
    match op {
        Bin::Equal => return B(order.is_some_and(|o| o.is_eq())),
        Bin::NotEqual => return B(order.is_none_or(|o| o.is_ne())),
        Bin::Less => return B(order.is_some_and(|o| o.is_lt())),
        Bin::LessEqual => return B(order.is_some_and(|o| o.is_le())),
        Bin::Greater => return B(order.is_some_and(|o| o.is_gt())),
        Bin::GreaterEqual => return B(order.is_some_and(|o| o.is_ge())),
        Bin::ShiftLeft => {
            return match a {
                I(a) => I(a.wrapping_shl(shift(b))),
                U(a) => U(a.wrapping_shl(shift(b))),
                a => panic!("移位的左边是 {a:?}"),
            };
        }
        Bin::ShiftRight => {
            return match a {
                I(a) => I(a.wrapping_shr(shift(b))),
                U(a) => U(a.wrapping_shr(shift(b))),
                a => panic!("移位的左边是 {a:?}"),
            };
        }
        _ => {}
    }
    match (op, a, b) {
        (Bin::Add, F(a), F(b)) => F(a + b),
        (Bin::Subtract, F(a), F(b)) => F(a - b),
        (Bin::Multiply, F(a), F(b)) => F(a * b),
        (Bin::Divide, F(a), F(b)) => F(a / b),
        (Bin::Modulo, F(a), F(b)) => F(a % b),
        (Bin::Add, I(a), I(b)) => I(a.wrapping_add(*b)),
        (Bin::Subtract, I(a), I(b)) => I(a.wrapping_sub(*b)),
        (Bin::Multiply, I(a), I(b)) => I(a.wrapping_mul(*b)),
        (Bin::Divide | Bin::Modulo, I(_), I(0)) | (Bin::Divide | Bin::Modulo, U(_), U(0)) => panic!("整数除以 0"),
        (Bin::Divide, I(a), I(b)) => I(a.wrapping_div(*b)),
        (Bin::Modulo, I(a), I(b)) => I(a.wrapping_rem(*b)),
        (Bin::And, I(a), I(b)) => I(a & b),
        (Bin::InclusiveOr, I(a), I(b)) => I(a | b),
        (Bin::ExclusiveOr, I(a), I(b)) => I(a ^ b),
        (Bin::Add, U(a), U(b)) => U(a.wrapping_add(*b)),
        (Bin::Subtract, U(a), U(b)) => U(a.wrapping_sub(*b)),
        (Bin::Multiply, U(a), U(b)) => U(a.wrapping_mul(*b)),
        (Bin::Divide, U(a), U(b)) => U(a / b),
        (Bin::Modulo, U(a), U(b)) => U(a % b),
        (Bin::And, U(a), U(b)) => U(a & b),
        (Bin::InclusiveOr, U(a), U(b)) => U(a | b),
        (Bin::ExclusiveOr, U(a), U(b)) => U(a ^ b),
        (Bin::And | Bin::LogicalAnd, B(a), B(b)) => B(a & b),
        (Bin::InclusiveOr | Bin::LogicalOr, B(a), B(b)) => B(a | b),
        (Bin::ExclusiveOr, B(a), B(b)) => B(a ^ b),
        _ => panic!("解释器不支持 {a:?} {op:?} {b:?}"),
    }
}

/// 高斯消元：行列式和逆。`a[列][行]`。
fn invert(m: &Value) -> (f64, Vec<Vec<f64>>) {
    let mut a: Vec<Vec<f64>> = m.items().iter().map(|c| c.fs().iter().map(|&v| v as f64).collect()).collect();
    let n = a.len();
    let mut inv: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| (i == j) as u8 as f64).collect()).collect();
    let mut det = 1.0;
    // 对列做初等变换：A·E = I，那么 E 就是逆
    for r in 0..n {
        let p = (r..n).max_by(|&x, &y| a[x][r].abs().total_cmp(&a[y][r].abs())).unwrap();
        if a[p][r] == 0.0 {
            return (0.0, inv);
        }
        if p != r {
            a.swap(p, r);
            inv.swap(p, r);
            det = -det;
        }
        let k = a[r][r];
        det *= k;
        for j in 0..n {
            a[r][j] /= k;
            inv[r][j] /= k;
        }
        for c in (0..n).filter(|&c| c != r) {
            let k = a[c][r];
            for j in 0..n {
                a[c][j] -= k * a[r][j];
                inv[c][j] -= k * inv[r][j];
            }
        }
    }
    (det, inv)
}

fn math(fun: Mf, a: &[Value]) -> Value {
    use Value::{F, I, U};
    let f1 = |f: fn(f32) -> f32| each(a, &|v| F(f(v[0].f())));
    let f2 = |f: fn(f32, f32) -> f32| each(a, &|v| F(f(v[0].f(), v[1].f())));
    let f3 = |f: fn(f32, f32, f32) -> f32| each(a, &|v| F(f(v[0].f(), v[1].f(), v[2].f())));
    let length = |v: &[f32]| dot(v, v).sqrt();
    match fun {
        Mf::Abs => each(a, &|v| match v[0] {
            F(v) => F(v.abs()),
            I(v) => I(v.wrapping_abs()),
            ref v => v.clone(),
        }),
        Mf::Min | Mf::Max => each(a, &|v| {
            let less = binary_scalar(Bin::Less, &v[0], &v[1]).b();
            v[if less == (fun == Mf::Min) { 0 } else { 1 }].clone()
        }),
        Mf::Clamp => each(a, &|v| {
            let v0 = if binary_scalar(Bin::Less, &v[0], &v[1]).b() { &v[1] } else { &v[0] };
            if binary_scalar(Bin::Less, &v[2], v0).b() { v[2].clone() } else { v0.clone() }
        }),
        Mf::Saturate => f1(|v| v.clamp(0.0, 1.0)),
        Mf::Sign => each(a, &|v| match v[0] {
            F(v) => F(if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 }),
            I(v) => I(v.signum()),
            ref v => panic!("sign 的参数是 {v:?}"),
        }),
        Mf::Cos => f1(f32::cos),
        Mf::Cosh => f1(f32::cosh),
        Mf::Sin => f1(f32::sin),
        Mf::Sinh => f1(f32::sinh),
        Mf::Tan => f1(f32::tan),
        Mf::Tanh => f1(f32::tanh),
        Mf::Acos => f1(f32::acos),
        Mf::Asin => f1(f32::asin),
        Mf::Atan => f1(f32::atan),
        Mf::Atan2 => f2(f32::atan2),
        Mf::Asinh => f1(f32::asinh),
        Mf::Acosh => f1(f32::acosh),
        Mf::Atanh => f1(f32::atanh),
        Mf::Radians => f1(f32::to_radians),
        Mf::Degrees => f1(f32::to_degrees),
        Mf::Ceil => f1(f32::ceil),
        Mf::Floor => f1(f32::floor),
        Mf::Round => f1(f32::round_ties_even),
        Mf::Fract => f1(|v| v - v.floor()),
        Mf::Trunc => f1(f32::trunc),
        // 结果是结构体：小数部分、整数部分
        Mf::Modf => Value::Agg(vec![f1(|v| v - v.trunc()), f1(f32::trunc)]),
        Mf::Ldexp => each(a, &|v| F(v[0].f() * 2f32.powi(v[1].int() as i32))),
        Mf::Exp => f1(f32::exp),
        Mf::Exp2 => f1(f32::exp2),
        Mf::Log => f1(f32::ln),
        Mf::Log2 => f1(f32::log2),
        Mf::Pow => f2(f32::powf),
        Mf::Sqrt => f1(f32::sqrt),
        Mf::InverseSqrt => f1(|v| 1.0 / v.sqrt()),
        Mf::Fma => f3(|x, y, z| x * y + z),
        Mf::Mix => f3(|x, y, t| x * (1.0 - t) + y * t),
        Mf::Step => f2(|edge, x| if x < edge { 0.0 } else { 1.0 }),
        Mf::SmoothStep => f3(|lo, hi, x| {
            let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }),
        Mf::Dot => match &a[0].items()[0] {
            F(_) => F(dot(&a[0].fs(), &a[1].fs())),
            I(_) => I(a[0].items().iter().zip(a[1].items()).map(|(a, b)| (a.int() * b.int()) as i32).sum()),
            _ => U(a[0].items().iter().zip(a[1].items()).map(|(a, b)| (a.int() * b.int()) as u32).sum()),
        },
        Mf::Outer => Value::Mat(a[1].fs().iter().map(|c| vecf(a[0].fs().iter().map(|r| r * c))).collect()),
        Mf::Cross => {
            let (a, b) = (a[0].fs(), a[1].fs());
            vecf([a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]])
        }
        Mf::Length => F(length(&a[0].fs())),
        Mf::Distance => F(length(&a[0].fs().iter().zip(a[1].fs()).map(|(a, b)| a - b).collect::<Vec<_>>())),
        Mf::Normalize => {
            let l = length(&a[0].fs());
            each(a, &|v| F(v[0].f() / l))
        }
        Mf::FaceForward => {
            let keep = dot(&a[1].fs(), &a[2].fs()) < 0.0;
            each(&a[..1], &|v| F(if keep { v[0].f() } else { -v[0].f() }))
        }
        Mf::Reflect => {
            let d = dot(&a[0].fs(), &a[1].fs());
            each(a, &|v| F(v[0].f() - 2.0 * d * v[1].f()))
        }
        Mf::Refract => {
            let (d, eta) = (dot(&a[0].fs(), &a[1].fs()), a[2].f());
            let k = 1.0 - eta * eta * (1.0 - d * d);
            each(&a[..2], &|v| F(if k < 0.0 { 0.0 } else { eta * v[0].f() - (eta * d + k.sqrt()) * v[1].f() }))
        }
        Mf::Transpose => {
            let rows = a[0].items()[0].items().len();
            Value::Mat((0..rows).map(|r| Value::Vec(a[0].items().iter().map(|c| c.items()[r].clone()).collect())).collect())
        }
        Mf::Determinant => F(invert(&a[0]).0 as f32),
        Mf::Inverse => {
            let (det, inv) = invert(&a[0]);
            assert!(det != 0.0, "求逆的矩阵是奇异的");
            Value::Mat(inv.iter().map(|c| vecf(c.iter().map(|&v| v as f32))).collect())
        }
        Mf::CountOneBits => each(a, &|v| match v[0] {
            I(v) => I(v.count_ones() as i32),
            U(v) => U(v.count_ones()),
            ref v => panic!("bitCount 的参数是 {v:?}"),
        }),
        Mf::ReverseBits => each(a, &|v| match v[0] {
            I(v) => I(v.reverse_bits()),
            U(v) => U(v.reverse_bits()),
            ref v => panic!("bitfieldReverse 的参数是 {v:?}"),
        }),
        f => panic!("解释器不支持的数学函数 {f:?}"),
    }
}
