//! 语法树 → 带类型的中间表示。
//!
//! 从 `main` 出发，用到什么才处理什么，所以没用到的函数、全局量、uniform 自然不在结果里。做的事：
//! 算类型、选重载、写全隐式转换；换掉兼容模式的内置量；有副作用的表达式拆成语句，剩下的都没有副作用；
//! 采样器参数按传进来的采样器各造一份函数；读深度图的地方换算。
//!
//! 内置量的替换照 Iris 82c5f0ad net/irisshaders/iris/pipeline/transform/transformer/{Common,Vanilla,Composite,CompositeDepth,
//! Depth,DHTerrain,Compatibility}Transformer.java。改动：在有类型的树上做，不是改文本；顶点输入统一成一张固定表。

use super::parse::*;
use super::types::{C, Ex, ExKind, FLOAT, INT, SamplerTy, Scalar, St, StructTy, Ty, UINT, VarId, swizzle};
use super::{VERTEX_INPUTS, fold};
use crate::Stage;
use crate::uniforms::Frequency;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// 程序是哪一类，决定内置量是什么。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// `gbuffers_*`、`shadow*`
    Geometry,
    /// 铺满屏幕的
    Fullscreen,
    /// `dh_*`
    Distant,
}

/// 翻译一个阶段要知道的。
pub struct Setup<'a> {
    pub stage: Stage,
    pub family: Family,
    /// 阴影用正向深度，`gl_FragCoord.z`、`gl_FragDepth` 不换算
    pub shadow: bool,
    /// 包用自己的贴图顶掉的采样器名
    pub overridden: &'a BTreeSet<String>,
    /// 自定义 uniform 的类型
    pub custom: &'a BTreeMap<String, String>,
    /// 包声明的 SSBO 的编号
    pub buffers: &'a BTreeSet<u32>,
    /// 包声明的图像
    pub images: &'a BTreeMap<String, crate::CustomImage>,
}

#[derive(Clone, Debug)]
pub struct VarInfo {
    /// 输出里怎么写它
    pub text: String,
    pub ty: Ty,
    pub constant: Option<Arc<[C]>>,
    pub writable: bool,
    /// 函数里的
    pub local: bool,
}

#[derive(Debug)]
pub struct Func {
    pub name: String,
    pub ret: Ty,
    /// 第二个是 `""`、`out `、`inout `
    pub params: Vec<(VarId, &'static str)>,
    pub body: Vec<St>,
}

/// 用到的采样器。先按名字再按类型排，两个阶段合在一起编号。
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SamplerUse {
    pub name: String,
    pub ty: SamplerTy,
}

/// 一个 SSBO 块。
#[derive(Clone, Debug)]
pub struct BufferUse {
    /// `binding = N`，也就是 `bufferObject.N`
    pub number: u32,
    /// 类型是结构体；最后一个成员可以是没写长度的数组，长度记成 0
    pub var: VarId,
    /// `unit.blocks` 的下标
    block: usize,
}

/// 直接读写的图像：计算着色器里的 `colorimgN`、`shadowcolorimgN`，和包自己声明的（`image.<名字>`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageUse {
    pub name: String,
    pub kind: Scalar,
    pub dim: u8,
}

/// `colorimg3` → (不是阴影的, 3)，`shadowcolorimg1` → (阴影的, 1)。
pub fn image_target(name: &str) -> Option<(bool, u32)> {
    let (shadow, n, most) = match name.strip_prefix("shadowcolorimg") {
        Some(n) => (true, n, 8),
        None => (false, name.strip_prefix("colorimg")?, crate::directives::MAX_COLOR_BUFFERS),
    };
    n.parse().ok().filter(|n| *n < most).map(|n| (shadow, n))
}

/// 计算着色器自己写的 `workGroups`、`workGroupsRender`。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compute {
    /// 一组多大
    pub local: [u32; 3],
    pub fixed: Option<[u32; 3]>,
    pub relative: Option<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gather {
    pub sampler: u32,
    pub component: u8,
    pub offset: Option<[i32; 2]>,
}

/// 阶段之间传的一个量。
#[derive(Clone, Debug)]
pub struct Varying {
    pub name: String,
    pub location: Option<u32>,
    pub var: VarId,
    pub flat: bool,
    pub noperspective: bool,
}

/// 几何着色器一次收什么、出什么。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Primitive {
    pub from: String,
    /// 收几个顶点
    pub corners: u32,
    pub to: String,
    pub max: u32,
}

#[derive(Debug, Default)]
pub struct Module {
    pub vars: Vec<VarInfo>,
    pub structs: Vec<Arc<StructTy>>,
    /// 要声明的全局变量
    pub privates: Vec<VarId>,
    /// 要声明的常量数组、常量结构体
    pub consts: Vec<VarId>,
    /// 被调用的在前
    pub funcs: Vec<Func>,
    /// 进入 `main` 之前做的，已经按声明的先后排好
    pub init: Vec<St>,
    pub main: String,
    pub samplers: Vec<SamplerUse>,
    pub images: Vec<ImageUse>,
    pub buffers: Vec<BufferUse>,
    /// 用到了原子操作：naga 的前端没有，只有官方 shaderc 编得了
    pub atomics: bool,
    /// `shared` 的变量
    pub shared: Vec<VarId>,
    /// 用到了 `memoryBarrier` 一类
    pub memory: bool,
    pub compute: Compute,
    pub gathers: Vec<Gather>,
    /// 用到的顶点输入，`VERTEX_INPUTS` 的下标
    pub inputs: BTreeSet<usize>,
    /// 顶点着色器写的，片元、几何着色器读的
    pub varyings: Vec<Varying>,
    /// 几何着色器写的
    pub emits: Vec<Varying>,
    pub primitive: Option<Primitive>,
    /// 几何着色器读的 `gl_in[i].gl_Position`
    pub corners: Option<VarId>,
    /// 片元输出的位置
    pub outputs: BTreeMap<u32, VarId>,
    pub frame: BTreeMap<String, String>,
    pub transform: BTreeSet<String>,
    pub push: BTreeSet<String>,
    pub position: Option<VarId>,
    pub depth: Option<VarId>,
    /// `gl_FragData[0]` 写过，alpha 测试看它
    pub alpha: Option<VarId>,
    pub hash: bool,
}

#[derive(Clone)]
enum Binding {
    Var(VarId),
    Sampler(u32),
    Image(u32),
}

fn has_bool(t: &Ty) -> bool {
    match t {
        Ty::Array(t, _) => has_bool(t),
        Ty::Struct(s) => s.fields.iter().any(|f| has_bool(&f.1)),
        t => matches!(t.parts(), Some((Scalar::Bool, _))),
    }
}

/// 图像的原子操作，坐标后面还有几个参数。
const ATOMICS: [(&str, usize); 8] = [
    ("imageAtomicAdd", 1), ("imageAtomicMin", 1), ("imageAtomicMax", 1), ("imageAtomicAnd", 1),
    ("imageAtomicOr", 1), ("imageAtomicXor", 1), ("imageAtomicExchange", 1), ("imageAtomicCompSwap", 2),
];

/// 函数配具体的采样器、图像时，图像的编号加上这一位。
const IMAGE: u32 = 1 << 31;

/// 名字指的全局的东西。
#[derive(Clone, Copy)]
enum Outer {
    Global(usize),
    /// 没有实例名的接口块里的成员
    Field(usize, usize),
    Block(usize),
}

struct Ctx {
    scopes: Vec<HashMap<Name, Binding>>,
    /// 正在写的语句，最里面的在最后
    code: Vec<Vec<St>>,
    ret: Ty,
    /// 会改全局量或者丢掉片元，不能挪动
    impure: bool,
}

impl Ctx {
    fn new(ret: Ty) -> Ctx {
        Ctx { scopes: vec![HashMap::new()], code: vec![Vec::new()], ret, impure: false }
    }
}

type FuncKey = (usize, Vec<u32>);

struct Lower<'a> {
    setup: &'a Setup<'a>,
    unit: &'a Unit,
    m: Module,
    funcs: HashMap<Name, Vec<usize>>,
    outer: HashMap<Name, Outer>,
    structs: HashMap<Name, usize>,
    struct_ty: HashMap<usize, Arc<StructTy>>,
    /// 处理过的全局量；`None` 是正在处理
    globals: HashMap<Name, Option<Ex>>,
    builtins: HashMap<&'static str, Option<Ex>>,
    instances: HashMap<FuncKey, Option<u32>>,
    impure: HashSet<u32>,
    /// 全局量的初值：声明的次序、语句
    init: Vec<(usize, Vec<St>)>,
    ctx: Ctx,
    /// 函数调用、全局量的初值、结构体成员套了几层
    depth: u32,
    /// 正在处理的语句、表达式一共套了几层，跨函数累计
    nest: u32,
    next: u32,
    /// 算过的实参类型，键是语法树里的地址（`unit` 不动，地址不变）
    types: HashMap<*const Expr, Ty>,
}

const DEPTH_SAMPLERS: &[&str] =
    &["depthtex0", "depthtex1", "depthtex2", "gdepthtex", "dhDepthTex", "dhDepthTex0", "dhDepthTex1", "vxDepthTexOpaque", "vxDepthTexTrans"];

pub fn lower(unit: &Unit, setup: &Setup) -> Res<Module> {
    let mut l = Lower {
        setup,
        unit,
        m: Module::default(),
        funcs: HashMap::new(),
        outer: HashMap::new(),
        structs: HashMap::new(),
        struct_ty: HashMap::new(),
        globals: HashMap::new(),
        builtins: HashMap::new(),
        instances: HashMap::new(),
        impure: HashSet::new(),
        init: Vec::new(),
        ctx: Ctx::new(Ty::Void),
        depth: 0,
        nest: 0,
        next: 0,
        types: HashMap::new(),
    };
    for (i, s) in unit.structs.iter().enumerate() {
        l.structs.entry(s.name.clone()).or_insert(i);
    }
    for (i, f) in unit.functions.iter().enumerate() {
        l.funcs.entry(f.name.clone()).or_default().push(i);
    }
    for (i, g) in unit.globals.iter().enumerate() {
        l.outer.entry(g.var.name.clone()).or_insert(Outer::Global(i));
    }
    for (b, block) in unit.blocks.iter().enumerate() {
        match &block.instance {
            Some((n, _)) => drop(l.outer.entry(n.clone()).or_insert(Outer::Block(b))),
            None => {
                for (i, f) in block.fields.fields.iter().enumerate() {
                    l.outer.entry(f.0.clone()).or_insert(Outer::Field(b, i));
                }
            }
        }
    }
    if setup.stage == Stage::Geometry {
        l.m.primitive = Some(l.primitive()?);
    }
    if setup.stage == Stage::Compute {
        l.m.compute = l.compute()?;
    }
    let end = unit.functions.last().map_or(0, |f| f.pos);
    let main = l.funcs.get("main").and_then(|v| v.iter().copied().find(|i| unit.functions[*i].params.is_empty()));
    let Some(main) = main else { return fail(end, "没有 main 函数") };
    let id = l.instance(main, vec![], unit.functions[main].pos)?;
    l.m.main = l.m.funcs[id as usize].name.clone();
    l.init.sort_by_key(|i| i.0);
    l.m.init = std::mem::take(&mut l.init).into_iter().flat_map(|i| i.1).collect();
    Ok(l.m)
}

/// 函数一个调一个、全局量的初值一个用一个、结构体一层套一层，最多这么多层：都是递归处理的，再深会爆栈。
const MAX_CHAIN: u32 = 256;
/// 语句和表达式的层数跨函数加起来的上限。只限每一段的深度不够：256 层函数里各套 2000 层表达式就是 50 万层。
const MAX_NEST: u32 = 8000;

fn unsupported<T>(pos: Pos, what: impl Into<String>) -> Res<T> {
    Err(Fail { pos: Some(pos), message: what.into(), unsupported: true })
}

/// 数值类型混用时用哪个。
fn promote(a: Scalar, b: Scalar) -> Scalar {
    a.max(b)
}

impl Lower<'_> {
    /// 往里走一层。
    fn deeper<T>(&mut self, pos: Pos, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.depth >= MAX_CHAIN {
            return fail(pos, "函数调用、初值或结构体套得太深");
        }
        self.depth += 1;
        let r = f(self);
        self.depth -= 1;
        r
    }

    /// 处理一层语句或表达式。
    fn nested<T>(&mut self, pos: Pos, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.nest >= MAX_NEST {
            return fail(pos, "语句和表达式套得太深");
        }
        self.nest += 1;
        let r = f(self);
        self.nest -= 1;
        r
    }

    // ───────────────────────── 变量和语句 ─────────────────────────

    /// 输出里不重复的名字。
    fn name(&mut self, base: &str) -> String {
        self.next += 1;
        // 连着的下划线、非 ASCII 的字母在 GLSL 里不能用
        let mut clean = String::new();
        for c in base.chars().take(40) {
            let c = if c.is_ascii_alphanumeric() { c } else { '_' };
            if c != '_' || !clean.ends_with('_') {
                clean.push(c);
            }
        }
        format!("v_{}_{}", clean.trim_matches('_'), self.next).replace("__", "_")
    }

    fn new_var(&mut self, base: &str, ty: Ty, local: bool) -> VarId {
        let text = self.name(base);
        self.raw(text, ty, local, true)
    }

    fn raw(&mut self, text: String, ty: Ty, local: bool, writable: bool) -> VarId {
        self.m.vars.push(VarInfo { text, ty, constant: None, writable, local });
        self.m.vars.len() as VarId - 1
    }

    /// 直接引用输出里的一段文字，例如 `gl_FragCoord`。
    fn text(&mut self, text: impl Into<String>, ty: Ty) -> Ex {
        let v = self.raw(text.into(), ty, false, false);
        self.var(v)
    }

    fn private(&mut self, base: &str, ty: Ty) -> VarId {
        let v = self.new_var(base, ty, false);
        self.m.privates.push(v);
        v
    }

    fn var(&self, v: VarId) -> Ex {
        Ex { ty: self.m.vars[v as usize].ty.clone(), kind: ExKind::Var(v) }
    }

    /// 名字对应的常量：标量、向量、矩阵直接用值，数组和结构体声明成常量再引用。
    fn constant(&mut self, base: &str, value: Ex) -> VarId {
        let v = self.new_var(base, value.ty.clone(), false);
        let info = &mut self.m.vars[v as usize];
        info.writable = false;
        info.constant = value.value().cloned();
        v
    }

    /// 读一个变量。
    fn read(&mut self, v: VarId) -> Ex {
        let info = &self.m.vars[v as usize];
        match &info.constant {
            Some(c) if !matches!(info.ty, Ty::Array(..) | Ty::Struct(_)) => Ex::constant(info.ty.clone(), c.clone()),
            Some(_) => {
                if !self.m.consts.contains(&v) {
                    self.m.consts.push(v);
                }
                self.var(v)
            }
            None => self.var(v),
        }
    }

    fn emit(&mut self, s: St) {
        if let Some(c) = self.ctx.code.last_mut() {
            c.push(s);
        }
    }

    /// 在新的一段里做，返回写出来的语句。
    fn capture<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<(T, Vec<St>)> {
        self.ctx.code.push(Vec::new());
        let r = f(self);
        let code = self.ctx.code.pop().unwrap_or_default();
        Ok((r?, code))
    }

    fn scoped<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        self.ctx.scopes.push(HashMap::new());
        let r = f(self);
        self.ctx.scopes.pop();
        r
    }

    /// 存进临时变量。
    fn spill(&mut self, e: Ex) -> Ex {
        let v = self.new_var("t", e.ty.clone(), true);
        self.emit(St::Decl(v, Some(e)));
        self.var(v)
    }

    /// 要写好几遍的：简单的原样，否则存起来。
    fn reuse(&mut self, e: Ex) -> Ex {
        if e.is_simple() { e } else { self.spill(e) }
    }

    /// 按从左到右的次序算；后面的有副作用时，前面的先存起来。
    fn many(&mut self, list: &[&Expr]) -> Res<Vec<Ex>> {
        let mut out: Vec<Ex> = Vec::new();
        for e in list {
            let (v, code) = self.capture(|l| l.ex(e))?;
            self.settle(&mut out, code);
            out.push(v);
        }
        Ok(out)
    }

    /// `code` 要接在 `done` 之后做：先把 `done` 固定下来。
    fn settle(&mut self, done: &mut [Ex], code: Vec<St>) {
        if code.is_empty() {
            return;
        }
        for o in done {
            if o.value().is_none() && !matches!(o.kind, ExKind::Sampler(_) | ExKind::Image(_)) {
                *o = self.spill(o.clone());
            }
        }
        code.into_iter().for_each(|s| self.emit(s));
    }

    // ───────────────────────── 造表达式 ─────────────────────────

    fn binary_ex(ty: Ty, op: &'static str, a: Ex, b: Ex) -> Ex {
        if let (Some(x), Some(y)) = (a.value(), b.value())
            && let Some(v) = fold::binary(op, x, y)
        {
            return Ex::constant(ty, v);
        }
        Ex { ty, kind: ExKind::Binary(op, a.into(), b.into()) }
    }

    /// 标量、向量换分量类型；标量配成向量。
    fn cast(e: Ex, s: Scalar, n: u8) -> Ex {
        let Some((from, have)) = e.ty.parts() else { return e };
        if from == s && have == n {
            return e;
        }
        let ty = Ty::vec(s, n);
        if let Some(v) = e.value() {
            let v: Vec<C> = (0..n as usize).map(|i| v[i.min(v.len() - 1)].to(s)).collect();
            return Ex::constant(ty, v);
        }
        // 先换类型再配开，每一步都是 naga 认得的写法
        let e = if from == s { e } else { Ex { ty: Ty::vec(s, have), kind: ExKind::Make(vec![e]) } };
        if have == n { e } else { Ex { ty, kind: ExKind::Make(vec![e]) } }
    }

    fn make(ty: Ty, args: Vec<Ex>) -> Ex {
        if args.iter().all(|a| a.value().is_some()) {
            let all: Vec<C> = args.iter().filter_map(|a| a.value()).flat_map(|v| v.iter().copied()).collect();
            return Ex::constant(ty, all);
        }
        Ex { ty, kind: ExKind::Make(args) }
    }

    fn call(ty: Ty, name: &'static str, args: Vec<Ex>) -> Ex {
        if args.iter().all(|a| a.value().is_some()) {
            let v: Vec<(&Ty, &[C])> = args.iter().filter_map(|a| Some((&a.ty, &**a.value()?))).collect();
            if let Some(v) = fold::builtin(name, &v) {
                return Ex::constant(ty, v);
            }
        }
        Ex { ty, kind: ExKind::Builtin(name, args) }
    }

    fn swizzled(e: Ex, parts: Vec<u8>) -> Ex {
        let Some((s, n)) = e.ty.parts() else { return e };
        let ty = Ty::vec(s, parts.len() as u8);
        if let Some(v) = e.value() {
            return Ex::constant(ty, parts.iter().map(|i| v[*i as usize]).collect::<Vec<_>>());
        }
        if n == 1 {
            // 标量取 .xxx
            return if parts.len() == 1 { e } else { Ex { ty, kind: ExKind::Make(vec![e]) } };
        }
        if parts.len() == n as usize && parts.iter().enumerate().all(|(i, p)| i == *p as usize) {
            return e;
        }
        match e.kind {
            ExKind::Swizzle(inner, p) => {
                let parts = parts.iter().map(|i| p[*i as usize]).collect();
                Self::swizzled(*inner, parts)
            }
            _ => Ex { ty, kind: ExKind::Swizzle(e.into(), parts) },
        }
    }

    fn component(e: &Ex, i: u8) -> Ex {
        Self::swizzled(e.clone(), vec![i])
    }

    /// 取下标。`e` 不是变量又是动态下标时先存起来。
    fn index(&mut self, e: Ex, i: Ex, pos: Pos) -> Res<Ex> {
        let Some(ty) = e.ty.element() else { return fail(pos, format!("{} 不能取下标", e.ty.glsl())) };
        if !matches!(i.ty, Ty::Scalar(Scalar::Int | Scalar::Uint)) {
            return fail(pos, "下标要是整数");
        }
        if let Some(v) = i.value() {
            let n = v[0].int();
            // 长度 0 的是 SSBO 里没写长度的
            if n < 0 || (e.ty.len() > 0 && n >= e.ty.len() as i64) {
                return fail(pos, format!("下标 {n} 超出范围，长度是 {}", e.ty.len()));
            }
            let known = match &e.kind {
                ExKind::Const(v) => Some(v.clone()),
                ExKind::Var(v) => self.m.vars[*v as usize].constant.clone(),
                _ => None,
            };
            if let (Some(v), Some(size)) = (known, ty.count()) {
                let at = n as usize * size as usize;
                return Ok(Ex::constant(ty, &v[at..at + size as usize]));
            }
            if e.ty.parts().is_some() {
                return Ok(Self::component(&e, n as u8));
            }
            return Ok(Ex { ty, kind: ExKind::Index(e.into(), Ex::int(n as i32).into()) });
        }
        let direct = |mut e: &Ex| {
            while let ExKind::Index(a, _) | ExKind::Field(a, _) = &e.kind {
                e = a;
            }
            matches!(e.kind, ExKind::Var(_))
        };
        let e = if direct(&e) { e } else { self.spill(e) };
        Ok(Ex { ty, kind: ExKind::Index(e.into(), i.into()) })
    }

    fn column(&mut self, m: &Ex, c: u8, pos: Pos) -> Res<Ex> {
        self.index(m.clone(), Ex::int(c as i32), pos)
    }

    /// 隐式转换（GLSL 4.60 4.1.10），`None` 是转不了。
    fn implicit(e: &Ex, to: &Ty) -> Option<Ex> {
        if e.ty == *to {
            return Some(e.clone());
        }
        let ((a, n), (b, m)) = (e.ty.parts()?, to.parts()?);
        (n == m && a != Scalar::Bool && b > a).then(|| Self::cast(e.clone(), b, n))
    }

    fn coerce(&self, e: Ex, to: &Ty, pos: Pos) -> Res<Ex> {
        match Self::implicit(&e, to) {
            Some(e) => Ok(e),
            None => fail(pos, format!("{} 不能当 {} 用", e.ty.glsl(), to.glsl())),
        }
    }

    // ───────────────────────── 类型 ─────────────────────────

    fn base_type(&mut self, t: &TypeRef) -> Res<Ty> {
        if let Some(i) = self.structs.get(&t.name).copied() {
            return Ok(Ty::Struct(self.deeper(t.pos, |l| l.struct_type(i))?));
        }
        let image = [("iimage", Scalar::Int), ("uimage", Scalar::Uint), ("image", Scalar::Float)].iter().find_map(|(p, kind)| {
            let dim = match t.name.strip_prefix(p)? {
                "1D" => 1,
                "2D" => 2,
                "3D" => 3,
                _ => return None,
            };
            Some(Ty::Image(*kind, dim))
        });
        match image.or_else(|| Ty::builtin(&t.name)) {
            Some(t) => Ok(t),
            None => unsupported(t.pos, format!("类型 {}", t.name)),
        }
    }

    fn struct_type(&mut self, i: usize) -> Res<Arc<StructTy>> {
        if let Some(s) = self.struct_ty.get(&i) {
            return Ok(s.clone());
        }
        let s = &self.unit.structs[i];
        let ty = self.build_struct(s)?;
        self.struct_ty.insert(i, ty.clone());
        Ok(ty)
    }

    fn build_struct(&mut self, s: &Struct) -> Res<Arc<StructTy>> {
        let mut fields = Vec::new();
        for (n, t) in &s.fields {
            fields.push((n.clone(), self.ty(t)?));
        }
        let ty = Arc::new(StructTy { name: self.name(&s.name), fields });
        self.m.structs.push(ty.clone());
        Ok(ty)
    }

    /// `length` 给没写长度的那一维（最外面的）。
    fn ty_with(&mut self, t: &TypeRef, mut length: Option<u32>) -> Res<Ty> {
        let mut dims = Vec::new();
        for d in &t.dims {
            dims.push(match d {
                Some(e) => {
                    let (v, _) = self.capture(|l| l.ex(e))?;
                    match v.value().map(|v| v[0]) {
                        Some(C::I(n)) if n > 0 => n as u32,
                        Some(C::U(n)) if n > 0 => n,
                        _ => return fail(e.pos, "数组的长度要是大于 0 的整数常量"),
                    }
                }
                None => match length.take() {
                    Some(n) => n,
                    None => return fail(t.pos, "数组没有写长度"),
                },
            });
        }
        let mut ty = self.base_type(t)?;
        for n in dims.into_iter().rev() {
            ty = Ty::Array(ty.into(), n);
        }
        if ty.count().is_none() {
            return fail(t.pos, "数组太大");
        }
        Ok(ty)
    }

    fn ty(&mut self, t: &TypeRef) -> Res<Ty> {
        self.ty_with(t, None)
    }

    /// 声明的类型和初值。没写长度的数组从初值得到长度。
    fn typed_init(&mut self, v: &Var) -> Res<(Ty, Option<Ex>)> {
        let Some(init) = &v.init else { return Ok((self.ty(&v.ty)?, None)) };
        if let Kind::List(items) = &init.kind {
            let ty = self.ty_with(&v.ty, Some(items.len() as u32))?;
            let e = self.list(&ty, items, init.pos)?;
            return Ok((ty, Some(e)));
        }
        let e = self.ex(init)?;
        let ty = self.ty_with(&v.ty, Some(e.ty.len()))?;
        let e = self.coerce(e, &ty, init.pos)?;
        Ok((ty, Some(e)))
    }

    /// `{a, b}` 按类型展开。
    fn list(&mut self, ty: &Ty, items: &[Expr], pos: Pos) -> Res<Ex> {
        let want: Vec<Ty> = match ty {
            Ty::Struct(s) => s.fields.iter().map(|f| f.1.clone()).collect(),
            t => match t.element() {
                Some(e) => vec![e; t.len() as usize],
                None => return fail(pos, format!("{} 不能用花括号的初值", ty.glsl())),
            },
        };
        if want.len() != items.len() {
            return fail(pos, format!("花括号里要有 {} 个值，写了 {} 个", want.len(), items.len()));
        }
        let mut out: Vec<Ex> = Vec::new();
        for (t, e) in want.iter().zip(items) {
            let (v, code) = self.capture(|l| match &e.kind {
                Kind::List(inner) => l.list(t, inner, e.pos),
                _ => {
                    let v = l.ex(e)?;
                    l.coerce(v, t, e.pos)
                }
            })?;
            self.settle(&mut out, code);
            out.push(v);
        }
        Ok(Self::make(ty.clone(), out))
    }

    // ───────────────────────── 名字 ─────────────────────────

    fn find(&mut self, name: &Name, pos: Pos) -> Res<Ex> {
        let local = self.ctx.scopes.iter().rev().find_map(|s| s.get(name)).cloned();
        match local {
            Some(Binding::Var(v)) => return Ok(self.read(v)),
            Some(Binding::Sampler(s)) => return Ok(Ex { ty: Ty::Sampler(self.m.samplers[s as usize].ty), kind: ExKind::Sampler(s) }),
            Some(Binding::Image(i)) => {
                let u = &self.m.images[i as usize];
                return Ok(Ex { ty: Ty::Image(u.kind, u.dim), kind: ExKind::Image(i) });
            }
            None => {}
        }
        // `gl_` 开头的重新声明不管
        if !name.starts_with("gl_")
            && let Some(o) = self.outer.get(name).copied()
        {
            match self.globals.get(name) {
                Some(Some(e)) => {
                    let e = e.clone();
                    return Ok(if let ExKind::Var(v) = e.kind { self.read(v) } else { e });
                }
                Some(None) => return fail(pos, format!("{name} 的初值用到了它自己")),
                None => {}
            }
            self.globals.insert(name.clone(), None);
            // 初值在全局的环境里算，看不到函数里的名字
            let saved = std::mem::replace(&mut self.ctx, Ctx::new(Ty::Void));
            let r = self.deeper(pos, |l| l.global(name, o, pos));
            let code = std::mem::replace(&mut self.ctx, saved).code.concat();
            let (order, e) = r?;
            if !code.is_empty() {
                self.init.push((order, code));
            }
            self.globals.insert(name.clone(), Some(e.clone()));
            return Ok(if let ExKind::Var(v) = e.kind { self.read(v) } else { e });
        }
        match self.builtin_name(name, pos)? {
            Some(e) => Ok(e),
            None => match self.core_name(name) {
                Some(s) => self.snippet(s),
                None => fail(pos, format!("没有声明 {name}")),
            },
        }
    }

    /// 第一次用到一个全局量。返回初值的次序和怎么引用它；初值的语句写在当前的环境里。
    fn global(&mut self, name: &Name, o: Outer, pos: Pos) -> Res<(usize, Ex)> {
        let unit = self.unit;
        let vertex = self.setup.stage == Stage::Vertex;
        let g = match o {
            Outer::Global(i) => &unit.globals[i],
            Outer::Field(b, i) if unit.blocks[b].quals.storage == Storage::Buffer => {
                let e = self.buffer(b, pos)?;
                let Ty::Struct(s) = &e.ty else { return fail(pos, "SSBO 的类型不对") };
                let ty = s.fields[i].1.clone();
                return Ok((0, Ex { ty, kind: ExKind::Field(e.into(), i) }));
            }
            Outer::Block(b) if unit.blocks[b].quals.storage == Storage::Buffer => return Ok((0, self.buffer(b, pos)?)),
            Outer::Field(b, i) => {
                let block = &unit.blocks[b];
                let link = format!("{}.{name}", block.fields.name);
                let ty = self.block_type(block, |l| l.ty(&block.fields.fields[i].1), pos)?;
                return Ok((0, self.varying(link, ty, &block.quals)?));
            }
            Outer::Block(b) => {
                let block = &unit.blocks[b];
                let ty = self.block_type(block, |l| Ok(Ty::Struct(l.build_struct(&block.fields)?)), pos)?;
                return Ok((0, self.varying(block.fields.name.to_string(), ty, &block.quals)?));
            }
        };
        let order = match o {
            Outer::Global(i) => i,
            _ => 0,
        };
        let var = &g.var;
        let e = match g.quals.storage {
            Storage::Uniform => self.uniform(var)?,
            Storage::Shared if self.setup.stage == Stage::Compute => {
                let ty = self.ty(&var.ty)?;
                let v = self.new_var(name, ty, false);
                self.m.shared.push(v);
                self.var(v)
            }
            Storage::In | Storage::Out | Storage::Varying | Storage::Attribute if self.setup.stage == Stage::Compute => {
                return fail(pos, format!("计算着色器里不能有输入输出 {name}"));
            }
            Storage::Buffer | Storage::Shared => return fail(pos, format!("{name} 不能声明成 buffer、shared")),
            Storage::Attribute | Storage::In if vertex => {
                let ty = self.ty(&var.ty)?;
                self.attribute(name, ty, var.pos)?
            }
            // 片元着色器里没有 attribute，写了就当 in
            Storage::Varying | Storage::In | Storage::Attribute => {
                let ty = self.varying_ty(&var.ty, &g.quals)?;
                self.varying(name.to_string(), ty, &g.quals)?
            }
            Storage::Out if self.setup.stage != Stage::Fragment => {
                let ty = self.ty(&var.ty)?;
                self.varying(name.to_string(), ty, &g.quals)?
            }
            Storage::Out => {
                let ty = self.ty(&var.ty)?;
                let at = match &g.quals.location {
                    Some(e) => self.whole(e)?,
                    // 没写位置的按声明的先后
                    None => {
                        let outs = unit.globals.iter().filter(|g| g.quals.storage == Storage::Out);
                        outs.take_while(|g| g.var.name != *name).count() as u32
                    }
                };
                if ty.parts().is_none() {
                    return unsupported(pos, format!("片元输出 {name} 的类型 {}", ty.glsl()));
                }
                let v = self.private(name, ty);
                self.m.outputs.insert(at, v);
                self.var(v)
            }
            Storage::Const | Storage::None | Storage::InOut => {
                let (ty, init) = self.typed_init(var)?;
                match init {
                    Some(e) if g.quals.is_const && e.value().is_some() => {
                        let v = self.constant(name, e);
                        self.var(v)
                    }
                    init => {
                        let v = self.private(name, ty);
                        let e = self.var(v);
                        if let Some(i) = init {
                            self.emit(St::Assign(e.clone(), i));
                        }
                        e
                    }
                }
            }
        };
        Ok((order, e))
    }

    /// 第一次用到一个 `buffer` 块。
    fn buffer(&mut self, b: usize, pos: Pos) -> Res<Ex> {
        if let Some(u) = self.m.buffers.iter().find(|u| u.block == b) {
            return Ok(self.var(u.var));
        }
        let unit = self.unit;
        let block = &unit.blocks[b];
        let name = &block.fields.name;
        if block.instance.as_ref().is_some_and(|i| !i.1.is_empty()) {
            return unsupported(pos, format!("SSBO 的数组 {name}"));
        }
        // 没写的是 0 号
        let number = match block.quals.layout.iter().rev().find(|l| &*l.0 == "binding") {
            Some((_, Some(e))) => self.whole(e)?,
            _ => 0,
        };
        if !self.setup.buffers.contains(&number) {
            return fail(pos, format!("{name} 用的 bufferObject.{number} 没有在 shaders.properties 里声明"));
        }
        let mut fields = Vec::new();
        for (i, (n, t)) in block.fields.fields.iter().enumerate() {
            let open = i + 1 == block.fields.fields.len() && matches!(t.dims.first(), Some(None));
            let mut ty = self.ty_with(t, open.then_some(1))?;
            if let Ty::Array(_, len) = &mut ty
                && open
            {
                *len = 0;
            }
            if has_bool(&ty) {
                return unsupported(t.pos, format!("SSBO {name} 里的 bool"));
            }
            fields.push((n.clone(), ty));
        }
        let ty = Ty::Struct(Arc::new(StructTy { name: self.name(name), fields }));
        let var = self.new_var(name, ty, false);
        self.m.buffers.push(BufferUse { number, var, block: b });
        Ok(self.var(var))
    }

    fn block_type(&mut self, b: &Block, ty: impl FnOnce(&mut Self) -> Res<Ty>, pos: Pos) -> Res<Ty> {
        match b.quals.storage {
            Storage::Uniform => return unsupported(pos, format!("自定义 uniform 块 {}", b.fields.name)),
            _ => {}
        }
        let mut ty = ty(self)?;
        if let Some((_, dims)) = &b.instance {
            for d in dims.iter().rev() {
                let n = match (d, &self.m.primitive) {
                    (Some(d), _) => self.whole(d)?,
                    (None, Some(p)) if b.quals.storage == Storage::In => p.corners,
                    _ => return fail(pos, "数组没有写长度"),
                };
                ty = Ty::Array(ty.into(), n);
            }
        }
        Ok(ty)
    }

    fn primitive(&mut self) -> Res<Primitive> {
        let unit = self.unit;
        let (mut from, mut to, mut max) = (None, None, 0);
        for q in &unit.layouts {
            for (key, value) in &q.layout {
                match (q.storage, &**key, value) {
                    (Storage::In, k, None) => {
                        let n = match k {
                            "points" => 1,
                            "lines" => 2,
                            "triangles" => 3,
                            "lines_adjacency" => 4,
                            "triangles_adjacency" => 6,
                            _ => continue,
                        };
                        from = Some((k.to_string(), n));
                    }
                    (Storage::In, "invocations", Some(_)) => return Err(Fail { pos: None, message: "几何着色器的 invocations".into(), unsupported: true }),
                    (Storage::Out, "max_vertices", Some(e)) => max = self.whole(e)?,
                    (Storage::Out, k @ ("points" | "line_strip" | "triangle_strip"), None) => to = Some(k.to_string()),
                    _ => {}
                }
            }
        }
        match (from, to) {
            (Some((from, corners)), Some(to)) if max > 0 => Ok(Primitive { from, corners, to, max }),
            _ => Err(Fail { pos: None, message: "几何着色器没有写明收什么、出什么".into(), unsupported: false }),
        }
    }

    /// 组的大小和组数（ComputeDirectiveParser.java）。
    fn compute(&mut self) -> Res<Compute> {
        let unit = self.unit;
        let mut c = Compute { local: [1; 3], ..Compute::default() };
        for (key, value) in unit.layouts.iter().filter(|q| q.storage == Storage::In).flat_map(|q| &q.layout) {
            if let (Some(i), Some(e)) = (["local_size_x", "local_size_y", "local_size_z"].iter().position(|k| *k == &**key), value) {
                c.local[i] = self.whole(e)?.max(1);
            }
        }
        for name in ["workGroups", "workGroupsRender"] {
            let Some(g) = unit.globals.iter().find(|g| *g.var.name == *name && g.quals.is_const) else { continue };
            let e = self.find(&g.var.name, g.var.pos)?;
            match (name, &e.ty, e.value()) {
                ("workGroups", Ty::Vec(Scalar::Int, 3), Some(v)) => c.fixed = Some([0, 1, 2].map(|i| v[i].int().clamp(0, u32::MAX as i64) as u32)),
                ("workGroupsRender", Ty::Vec(Scalar::Float, 2), Some(v)) => c.relative = Some([v[0].f(), v[1].f()]),
                _ => return fail(g.var.pos, format!("{name} 的写法不对")),
            }
        }
        Ok(c)
    }

    /// 几何着色器的输入没写长度的，按收几个顶点。
    fn varying_ty(&mut self, t: &TypeRef, q: &Qualifiers) -> Res<Ty> {
        match &self.m.primitive {
            Some(p) if q.storage != Storage::Out => {
                let n = p.corners;
                self.ty_with(t, Some(n))
            }
            _ => self.ty(t),
        }
    }

    /// 整数常量。
    fn whole(&mut self, e: &Expr) -> Res<u32> {
        let v = self.ex(e)?;
        match v.value().map(|v| v[0]) {
            Some(C::I(n)) if n >= 0 => Ok(n as u32),
            Some(C::U(n)) => Ok(n),
            _ => fail(e.pos, "这里要写不小于 0 的整数常量"),
        }
    }

    fn varying(&mut self, name: String, ty: Ty, q: &Qualifiers) -> Res<Ex> {
        let location = match &q.location {
            Some(e) => Some(self.whole(e)?),
            None => None,
        };
        let var = self.private(&name, ty);
        let list = if self.m.primitive.is_some() && q.storage == Storage::Out { &mut self.m.emits } else { &mut self.m.varyings };
        list.push(Varying { name, location, var, flat: q.flat, noperspective: q.noperspective });
        Ok(self.var(var))
    }

    /// 包声明的顶点输入：固定表里的那个，转成包写的类型。
    fn attribute(&mut self, name: &Name, ty: Ty, pos: Pos) -> Res<Ex> {
        let full = self.setup.family == Family::Fullscreen;
        let source = match &**name {
            "vaPosition" => "iris_in_iris_Position",
            "vaUV0" if self.setup.family != Family::Distant => "iris_in_iris_UV0",
            _ if full => "vec4(0.0, 0.0, 0.0, 1.0)",
            "mc_Entity" if self.setup.family == Family::Geometry => "iris_in_mc_Entity",
            "mc_midTexCoord" if self.setup.family == Family::Geometry => "iris_in_mc_midTexCoord",
            "at_tangent" if self.setup.family == Family::Geometry => "iris_in_at_tangent",
            // 字节归一化的，乘回方块的 1/64
            "at_midBlock" if self.setup.family == Family::Geometry => "iris_in_at_midBlock * 127.0",
            "vaColor" if self.setup.family == Family::Geometry => "iris_in_iris_Color * iris_transform_ColorModulator",
            "vaColor" => "iris_in_iris_Color",
            "vaUV1" if self.setup.family == Family::Geometry => "iris_in_iris_UV1",
            "vaUV2" => "iris_in_iris_UV2",
            "vaNormal" => "iris_in_iris_Normal",
            // OpenGL 里没有绑的顶点输入
            _ => "vec4(0.0, 0.0, 0.0, 1.0)",
        };
        let e = self.snippet(source)?;
        let Some((s, n)) = ty.parts() else { return fail(pos, format!("顶点输入 {name} 的类型 {} 不行", ty.glsl())) };
        let e = Self::fit(&self.keep(e), s, n);
        let v = self.private(name, ty);
        let to = self.var(v);
        self.emit(St::Assign(to.clone(), e));
        Ok(to)
    }

    /// 存进全局的临时变量；全局环境里的语句最后都接在 `main` 前面，局部变量也行。
    fn keep(&mut self, e: Ex) -> Ex {
        self.reuse(e)
    }

    /// 多的分量丢掉，少的补 0，第四个补 1（没给全的顶点输入在 OpenGL 里就是这样）。
    fn fit(e: &Ex, s: Scalar, n: u8) -> Ex {
        let Some((_, have)) = e.ty.parts() else { return e.clone() };
        if have >= n {
            return Self::cast(Self::swizzled(e.clone(), (0..n).collect()), s, n);
        }
        let mut parts = vec![Self::cast(e.clone(), s, have)];
        parts.extend((have..n).map(|i| Self::cast(Ex::int((i == 3) as i32), s, 1)));
        Self::make(Ty::vec(s, n), parts)
    }

    fn sampler(&mut self, name: &str, ty: SamplerTy) -> Ex {
        let u = SamplerUse { name: name.into(), ty };
        let i = self.m.samplers.iter().position(|s| *s == u).unwrap_or_else(|| {
            self.m.samplers.push(u);
            self.m.samplers.len() - 1
        });
        Ex { ty: Ty::Sampler(ty), kind: ExKind::Sampler(i as u32) }
    }

    fn uniform(&mut self, var: &Var) -> Res<Ex> {
        let name = &*var.name;
        let (ty, init) = if var.init.is_some() { self.typed_init(var)? } else { (self.ty(&var.ty)?, None) };
        if let Ty::Sampler(s) = ty {
            // 照 CommonTransformer 的 getGtextureRenameTargets；全屏程序里 gcolor 就是 colortex0，不改
            let main = name == "texture" || (name == "gcolor" && self.setup.family != Family::Fullscreen);
            return Ok(self.sampler(if main { "gtexture" } else { name }, s));
        }
        if let Ty::Image(kind, dim) = ty {
            // 声明过的盖过同名的颜色目标（IrisImages.addCustomImages 后加）
            let real = match (self.setup.images.get(name), image_target(name)) {
                (Some(i), _) => i.dim,
                (None, Some(_)) if self.setup.stage == Stage::Compute => 2,
                (None, Some(_)) => return unsupported(var.pos, format!("计算着色器以外直接读写颜色目标 {name}")),
                (None, None) => return fail(var.pos, format!("图像 {name} 没有在 shaders.properties 里声明")),
            };
            if real != dim as u32 {
                return fail(var.pos, format!("图像 {name} 是 {real} 维的，这里写成了 {dim} 维"));
            }
            let u = ImageUse { name: name.into(), kind, dim };
            self.m.images.push(u);
            return Ok(Ex { ty, kind: ExKind::Image(self.m.images.len() as u32 - 1) });
        }
        let default = init.filter(|i| i.value().is_some()).unwrap_or_else(|| Ex::zero(&ty));
        let given = if let Some(t) = self.setup.custom.get(name) {
            Ty::builtin(t).map(|t| self.frame(name, t))
        } else if let Some(s) = self.uniform_snippet(name) {
            Some(self.snippet(s)?)
        } else {
            match crate::uniforms::find(name) {
                Some(u) => match (u.frequency, Ty::builtin(u.ty)) {
                    (Frequency::Frame, Some(t)) => Some(self.frame(name, t)),
                    (Frequency::Draw, _) => self.push(name),
                    _ => None,
                },
                None => None,
            }
        };
        // 类型对不上：分量数一样的转过去，否则和 OpenGL 里设不进去一样，保持初值
        let e = match given {
            Some(e) if e.ty == ty => e,
            Some(e) => match (e.ty.parts(), ty.parts()) {
                (Some((_, a)), Some((s, b))) if a == b => Self::cast(e, s, b),
                _ => default,
            },
            None => default,
        };
        Ok(if e.value().is_some() {
            let v = self.constant(name, e);
            self.var(v)
        } else {
            e
        })
    }

    /// 不从块里直接读的 uniform：1.17 起核心模式的名字，和要拼出来的。
    fn uniform_snippet(&self, name: &str) -> Option<&'static str> {
        Some(match name {
            "modelViewMatrix" => "gl_ModelViewMatrix",
            "modelViewMatrixInverse" => "gl_ModelViewMatrixInverse",
            "projectionMatrix" => "gl_ProjectionMatrix",
            "projectionMatrixInverse" => "gl_ProjectionMatrixInverse",
            "normalMatrix" => "gl_NormalMatrix",
            "textureMatrix" => "gl_TextureMatrix[0]",
            "u_ModelViewProjectionMatrix" => "gl_ModelViewProjectionMatrix",
            "chunkOffset" | "modelOffset" if self.setup.family != Family::Fullscreen => "iris_transform_ModelOffset",
            "colorModulator" if self.setup.family != Family::Fullscreen => "iris_transform_ColorModulator",
            "gtextureSize" => "textureSize(iris_gtexture, 0)",
            // 引擎把平滑过的中心深度写进 1×1 的贴图（CompositeDepthTransformer）
            "centerDepthSmooth" => "texture2DLod(iris_centerDepthSmooth, vec2(0.5), 0.0).r",
            _ => return None,
        })
    }

    /// 核心模式的名字包没有声明也能用：Iris 按名字直接换（VanillaCoreTransformer、CompositeCoreTransformer）。
    fn core_name(&self, name: &str) -> Option<&'static str> {
        let (vertex, family) = (self.setup.stage == Stage::Vertex, self.setup.family);
        match name {
            _ if family == Family::Distant => None,
            "modelViewMatrix" | "modelViewMatrixInverse" | "projectionMatrix" | "projectionMatrixInverse" | "normalMatrix" | "textureMatrix"
            | "chunkOffset" => self.uniform_snippet(name),
            "vaPosition" if vertex => Some("iris_in_iris_Position"),
            "vaUV0" if vertex => Some("iris_in_iris_UV0"),
            _ if !vertex || family != Family::Geometry => None,
            "vaColor" => Some("iris_in_iris_Color * iris_transform_ColorModulator"),
            "vaUV1" => Some("iris_in_iris_UV1"),
            "vaUV2" => Some("iris_in_iris_UV2"),
            "vaNormal" => Some("iris_in_iris_Normal"),
            _ => None,
        }
    }

    fn frame(&mut self, name: &str, ty: Ty) -> Ex {
        self.m.frame.insert(name.into(), ty.glsl());
        // 块里不能放 bool
        let text = if ty == super::types::BOOL { format!("(iris_frame.u_{name} != 0)") } else { format!("iris_frame.u_{name}") };
        self.text(text, ty)
    }

    fn push(&mut self, name: &str) -> Option<Ex> {
        let name = if name == "alphaTestRef" { "iris_currentAlphaTest" } else { name };
        let m = super::PUSH.iter().find(|m| m.0 == name)?;
        self.m.push.insert(name.into());
        Some(self.text(format!("iris_push.u_{name}"), Ty::builtin(m.1)?))
    }

    /// 内置的一小段 GLSL。
    fn snippet(&mut self, source: &str) -> Res<Ex> {
        let e = parse_expr(source)?;
        // 只用内置函数，包里有同名的也不用它的；里面的名字都是 gl_、iris_ 开头，不会串
        let funcs = std::mem::take(&mut self.funcs);
        let r = self.ex(&e);
        self.funcs = funcs;
        r
    }

    /// 内置量。读一次和读几次一样，所以缓存。
    fn builtin_name(&mut self, name: &str, pos: Pos) -> Res<Option<Ex>> {
        use Family::*;
        if let Some(e) = self.builtins.get(name) {
            return Ok(e.clone());
        }
        let vertex = self.setup.stage == Stage::Vertex;
        let family = self.setup.family;
        // 翻译器自己的几类名字
        if let Some(n) = name.strip_prefix("iris_in_") {
            let i = VERTEX_INPUTS.iter().position(|v| v.0 == n);
            return Ok(i.filter(|_| vertex).and_then(|i| {
                self.m.inputs.insert(i);
                Some(self.text(format!("in_{n}"), Ty::builtin(VERTEX_INPUTS[i].1)?))
            }));
        }
        if let Some(n) = name.strip_prefix("iris_transform_") {
            let m = super::TRANSFORM.iter().find(|m| m.0 == n);
            return Ok(m.and_then(|m| {
                self.m.transform.insert(n.into());
                Some(self.text(format!("iris_transform.u_{n}"), Ty::builtin(m.1)?))
            }));
        }
        if let Some(n) = name.strip_prefix("iris_frame_") {
            return Ok(crate::uniforms::find(n).and_then(|u| Some(self.frame(n, Ty::builtin(u.ty)?))));
        }
        if self.setup.stage == Stage::Compute {
            let uvec3 = Ty::Vec(Scalar::Uint, 3);
            match name {
                "gl_GlobalInvocationID" | "gl_WorkGroupID" | "gl_LocalInvocationID" | "gl_NumWorkGroups" => return Ok(Some(self.text(name, uvec3))),
                "gl_LocalInvocationIndex" => return Ok(Some(self.text(name, UINT))),
                "gl_WorkGroupSize" => return Ok(Some(Ex::constant(uvec3, self.m.compute.local.map(C::U)))),
                "gl_FragCoord" | "gl_FragDepth" | "gl_FragColor" | "gl_FragData" | "gl_FrontFacing" | "gl_Position" => return Ok(None),
                _ => {}
            }
        }
        let float2d = SamplerTy { dim: 2, array: false, shadow: false, kind: Scalar::Float };
        match name {
            "iris_gtexture" => return Ok(Some(self.sampler("gtexture", float2d))),
            "iris_centerDepthSmooth" => return Ok(Some(self.sampler(name, float2d))),
            _ => {}
        }
        let source = match (name, family) {
            ("gl_ModelViewProjectionMatrix", _) => "(gl_ProjectionMatrix * gl_ModelViewMatrix)",
            ("gl_ModelViewProjectionMatrixInverse", _) => "(gl_ModelViewMatrixInverse * gl_ProjectionMatrixInverse)",
            ("gl_ModelViewMatrixTranspose", _) => "transpose(gl_ModelViewMatrix)",
            ("gl_ProjectionMatrixTranspose", _) => "transpose(gl_ProjectionMatrix)",
            ("gl_ModelViewProjectionMatrixTranspose", _) => "transpose(gl_ModelViewProjectionMatrix)",
            ("gl_ModelViewMatrix" | "gl_ModelViewMatrixInverse", Fullscreen) => "mat4(1.0)",
            // 把 0～1 的方块铺满屏幕
            ("gl_ProjectionMatrix", Fullscreen) => "mat4(2.0, 0.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 1.0)",
            ("gl_ProjectionMatrixInverse", Fullscreen) => "mat4(0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.0, 1.0)",
            ("gl_NormalMatrix", Fullscreen) => "mat3(1.0)",
            ("gl_ModelViewMatrix", _) => "iris_transform_ModelViewMat",
            ("gl_ModelViewMatrixInverse", _) => "iris_transform_ModelViewMatInverse",
            ("gl_ProjectionMatrix", _) => "iris_transform_ProjMat",
            ("gl_ProjectionMatrixInverse", _) => "iris_transform_ProjMatInverse",
            ("gl_NormalMatrix", _) => "iris_transform_NormalMat",
            // 区块淡入，-1 是没有（VanillaTransformer）
            ("mc_chunkFade", _) => "-1.0",
            ("gl_Color", Fullscreen) => "vec4(1.0)",
            ("gl_Vertex", Fullscreen) if vertex => "vec4(iris_in_iris_Position, 1.0)",
            ("gl_Vertex", _) if vertex => "vec4(iris_in_iris_Position + iris_transform_ModelOffset, 1.0)",
            ("gl_Normal", Fullscreen) if vertex => "vec3(0.0, 0.0, 1.0)",
            ("gl_Normal", _) if vertex => "iris_in_iris_Normal",
            ("gl_Color", Geometry) if vertex => "iris_in_iris_Color * iris_transform_ColorModulator",
            ("gl_Color", Distant) if vertex => "iris_in_iris_Color",
            ("gl_MultiTexCoord0", Geometry | Fullscreen) if vertex => "vec4(iris_in_iris_UV0, 0.0, 1.0)",
            ("gl_MultiTexCoord1" | "gl_MultiTexCoord2", Geometry) if vertex => "vec4(iris_in_iris_UV2, 0.0, 1.0)",
            // 贴图矩阵是单位阵，所以直接给 0～1 的（DHTerrainTransformer 的 _vert_tex_light_coord）
            ("gl_MultiTexCoord1" | "gl_MultiTexCoord2", Distant) if vertex => "vec4(vec2(iris_in_iris_UV2) * 0.00390625 + 0.03125, 0.0, 1.0)",
            ("gl_MultiTexCoord3", Geometry) if vertex => "vec4(iris_in_mc_midTexCoord, 0.0, 1.0)",
            ("dhMaterialId", Distant) if vertex => "iris_in_dhMaterialId",
            (n, _) if vertex && n.strip_prefix("gl_MultiTexCoord").is_some_and(|d| d.len() == 1 && d.as_bytes()[0] <= b'7') => {
                "vec4(0.0, 0.0, 0.0, 1.0)"
            }
            _ => "",
        };
        let vec4 = Ty::Vec(Scalar::Float, 4);
        let e = if !source.is_empty() {
            self.snippet(source)?
        } else {
            match name {
                "gl_Position" if self.setup.stage != Stage::Fragment => {
                    let v = self.private("position", vec4);
                    self.m.position = Some(v);
                    self.var(v)
                }
                "gl_VertexID" if vertex => self.text("int(gl_VertexIndex)", INT),
                "gl_InstanceID" if vertex => self.text("int(gl_InstanceIndex)", INT),
                "gl_FrontFacing" if !vertex => self.text("gl_FrontFacing", super::types::BOOL),
                "gl_FragCoord" if !vertex => {
                    let raw = self.text("gl_FragCoord", vec4.clone());
                    if self.setup.shadow {
                        raw
                    } else {
                        // 主画面是反向深度，包以为是正向的
                        let parts = [0, 1, 2, 3].map(|i| Self::component(&raw, i));
                        let [x, y, z, w] = parts;
                        let z = Self::binary_ex(FLOAT, "-", Ex::float(1.0), z);
                        Self::make(vec4, vec![x, y, z, w])
                    }
                }
                "gl_FragDepth" if !vertex => {
                    let v = self.private("depth", FLOAT);
                    self.m.depth = Some(v);
                    self.var(v)
                }
                "gl_FragColor" if !vertex => self.frag_data(0),
                // 阶段之间的老内置量
                "gl_FogFragCoord" => self.legacy_varying("gl_FogFragCoord", FLOAT),
                "gl_TexCoord" => self.legacy_varying("irs_texCoords", Ty::Array(vec4.into(), 8)),
                "gl_FrontColor" if vertex => self.legacy_varying("irs_Color", vec4),
                "gl_Color" if !vertex => self.legacy_varying("irs_Color", vec4),
                // 写了没有用的
                "gl_PointSize" if vertex => self.dummy(FLOAT),
                "gl_BackColor" | "gl_FrontSecondaryColor" | "gl_BackSecondaryColor" | "gl_ClipVertex" if vertex => self.dummy(vec4),
                "gl_Fog" => self.fog()?,
                "gl_FragData" | "gl_TextureMatrix" => return fail(pos, format!("{name} 的下标要是常量")),
                _ => return Ok(None),
            }
        };
        // 有的内置量写着几个输入，读的地方多时存起来更省；naga 会各算一遍，驱动会合并，不必管
        if let Some(n) = NAMES.iter().find(|n| **n == name) {
            self.builtins.insert(n, Some(e.clone()));
        }
        Ok(Some(e))
    }

    fn legacy_varying(&mut self, name: &str, ty: Ty) -> Ex {
        if let Some(v) = self.m.varyings.iter().find(|v| v.name == name) {
            return self.var(v.var);
        }
        let var = self.private(name, ty);
        self.m.varyings.push(Varying { name: name.into(), location: None, var, flat: false, noperspective: false });
        self.var(var)
    }

    fn dummy(&mut self, ty: Ty) -> Ex {
        let v = self.private("unused", ty);
        self.var(v)
    }

    fn fog(&mut self) -> Res<Ex> {
        let vec4 = Ty::Vec(Scalar::Float, 4);
        let field = |n: &str, t: Ty| (Name::from(n), t);
        let fields =
            vec![field("color", vec4), field("density", FLOAT), field("start", FLOAT), field("end", FLOAT), field("scale", FLOAT)];
        let s = Arc::new(StructTy { name: self.name("Fog"), fields });
        self.m.structs.push(s.clone());
        let mut parts = Vec::new();
        for p in [
            "vec4(iris_frame_fogColor, 1.0)",
            "iris_frame_fogDensity",
            "iris_frame_fogStart",
            "iris_frame_fogEnd",
            "1.0 / (iris_frame_fogEnd - iris_frame_fogStart)",
        ] {
            parts.push(self.snippet(p)?);
        }
        let v = self.private("fog", Ty::Struct(s.clone()));
        let e = self.var(v);
        // 只读 uniform，什么时候赋值都一样，放最前面
        self.init.push((0, vec![St::Assign(e.clone(), Self::make(Ty::Struct(s), parts))]));
        Ok(e)
    }

    fn frag_data(&mut self, i: u32) -> Ex {
        let v = match self.m.outputs.get(&i) {
            Some(v) => *v,
            None => {
                let v = self.private(&format!("data{i}"), Ty::Vec(Scalar::Float, 4));
                self.m.outputs.insert(i, v);
                v
            }
        };
        if i == 0 {
            self.m.alpha = Some(v);
        }
        self.var(v)
    }

    /// `gl_FragData[i]`、`gl_TextureMatrix[i]`。
    fn builtin_array(&mut self, e: &Expr, i: &Expr) -> Res<Option<Ex>> {
        let Kind::Name(n) = &e.kind else { return Ok(None) };
        let data = &**n == "gl_FragData" && self.setup.stage == Stage::Fragment;
        if !data && &**n != "gl_TextureMatrix" {
            return Ok(None);
        }
        let at = self.whole(i)?;
        if data {
            if at >= 32 {
                return fail(i.pos, "gl_FragData 的下标太大");
            }
            return Ok(Some(self.frag_data(at)));
        }
        let e = match (self.setup.family, at) {
            (Family::Geometry, 0) => self.snippet("iris_transform_TextureMat")?,
            // 0～240 的光照换成贴图坐标，照原版的 lightmap 贴图矩阵
            (Family::Geometry, 1 | 2) => self.snippet(
                "mat4(0.00390625, 0.0, 0.0, 0.0, 0.0, 0.00390625, 0.0, 0.0, 0.0, 0.0, 0.00390625, 0.0, 0.03125, 0.03125, 0.03125, 1.0)",
            )?,
            _ => self.snippet("mat4(1.0)")?,
        };
        Ok(Some(e))
    }

    // ───────────────────────── 表达式 ─────────────────────────

    fn ex(&mut self, e: &Expr) -> Res<Ex> {
        self.nested(e.pos, |l| l.ex_inner(e))
    }

    fn ex_inner(&mut self, e: &Expr) -> Res<Ex> {
        let pos = e.pos;
        Ok(match &e.kind {
            Kind::Int(v) => Ex::int(*v),
            Kind::Uint(v) => Ex::constant(UINT, [C::U(*v)]),
            Kind::Float(v) => Ex::float(*v),
            Kind::Bool(v) => Ex::constant(super::types::BOOL, [C::B(*v)]),
            Kind::Name(n) => self.find(n, pos)?,
            Kind::Unary(op, a) => {
                let a = self.ex(a)?;
                self.unary(op, a, pos)?
            }
            Kind::Step(op, prefix, a) => {
                let to = self.place(a)?;
                let old = if *prefix { None } else { Some(self.spill(to.clone())) };
                self.step(op, to.clone(), pos)?;
                old.unwrap_or(to)
            }
            Kind::Binary(op @ ("&&" | "||"), a, b) => {
                let a = self.boolean(a)?;
                let (b, code) = self.capture(|l| l.boolean(b))?;
                if code.is_empty() {
                    return Ok(self.logical(op, a, b));
                }
                // 右边有副作用：只在要算的时候做
                let r = self.spill(a);
                let mut code = code;
                code.push(St::Assign(r.clone(), b));
                let (yes, no) = if *op == "&&" { (code, vec![]) } else { (vec![], code) };
                self.emit(St::If(r.clone(), yes, no));
                r
            }
            Kind::Binary(op, a, b) => {
                let [a, b]: [Ex; 2] = self.many(&[a, b])?.try_into().unwrap_or_else(|_| unreachable!("两个进两个出"));
                self.binary(op, a, b, pos)?
            }
            Kind::Assign(op, a, b) => self.assign(op, a, b, pos)?,
            Kind::Select(c, a, b) => {
                let c = self.boolean(c)?;
                let (a, ca) = self.capture(|l| l.ex(a))?;
                let (b, cb) = self.capture(|l| l.ex(b))?;
                let ty = if a.ty == b.ty { a.ty.clone() } else { self.common(&a.ty, &b.ty, pos)? };
                let (a, b) = (self.coerce(a, &ty, pos)?, self.coerce(b, &ty, pos)?);
                if ca.is_empty() && cb.is_empty() {
                    if let Some(v) = c.value() {
                        return Ok(if v[0] == C::B(true) { a } else { b });
                    }
                    return Ok(Ex { ty, kind: ExKind::Select(c.into(), a.into(), b.into()) });
                }
                let v = self.new_var("t", ty, true);
                self.emit(St::Decl(v, None));
                let r = self.var(v);
                let (mut ca, mut cb) = (ca, cb);
                ca.push(St::Assign(r.clone(), a));
                cb.push(St::Assign(r.clone(), b));
                self.emit(St::If(c, ca, cb));
                r
            }
            Kind::Comma(v) => {
                let Some((last, first)) = v.split_last() else { return fail(pos, "空的表达式") };
                for e in first {
                    self.effect(e)?;
                }
                self.ex(last)?
            }
            Kind::Index(a, i) => {
                if let Some(e) = self.builtin_array(a, i)? {
                    return Ok(e);
                }
                let [a, i]: [Ex; 2] = self.many(&[a, i])?.try_into().unwrap_or_else(|_| unreachable!("两个进两个出"));
                self.index(a, i, pos)?
            }
            Kind::Member(a, m) if self.m.primitive.is_some() && matches!(&a.kind, Kind::Index(g, _) if matches!(&g.kind, Kind::Name(n) if &**n == "gl_in")) => {
                let Kind::Index(_, i) = &a.kind else { unreachable!("上面看过") };
                if &**m != "gl_Position" {
                    return unsupported(pos, format!("gl_in[].{m}"));
                }
                let i = self.ex(i)?;
                let v = match self.m.corners {
                    Some(v) => v,
                    None => {
                        let n = self.m.primitive.as_ref().map_or(1, |p| p.corners);
                        let v = self.private("corners", Ty::Array(Ty::Vec(Scalar::Float, 4).into(), n));
                        self.m.corners = Some(v);
                        v
                    }
                };
                let list = self.var(v);
                self.index(list, i, pos)?
            }
            Kind::Member(a, m) => {
                let a = self.ex(a)?;
                self.member(a, m, pos)?
            }
            Kind::Length(a) => {
                let (a, _) = self.capture(|l| l.ex(a))?;
                match a.ty {
                    Ty::Array(_, 0) => return unsupported(pos, "没写长度的数组的 length()"),
                    Ty::Array(..) | Ty::Vec(..) | Ty::Mat(..) => Ex::int(a.ty.len() as i32),
                    t => return fail(pos, format!("{} 没有 length()", t.glsl())),
                }
            }
            Kind::Construct(t, args) => {
                let args = self.many(&args.iter().collect::<Vec<_>>())?;
                let ty = self.ty_with(t, Some(args.len() as u32))?;
                self.construct(ty, args, pos)?
            }
            Kind::Call(n, args) => self.call_named(n, args, pos)?,
            Kind::List(_) => return fail(pos, "花括号只能当初值"),
        })
    }

    fn boolean(&mut self, e: &Expr) -> Res<Ex> {
        let v = self.ex(e)?;
        if v.ty != super::types::BOOL {
            return fail(e.pos, format!("这里要写 bool，得到 {}", v.ty.glsl()));
        }
        Ok(v)
    }

    fn logical(&self, op: &'static str, a: Ex, b: Ex) -> Ex {
        // 左边已经定了结果
        if let Some(v) = a.value() {
            return if (v[0] == C::B(true)) == (op == "&&") { b } else { a };
        }
        Self::binary_ex(super::types::BOOL, op, a, b)
    }

    fn common(&self, a: &Ty, b: &Ty, pos: Pos) -> Res<Ty> {
        match (a.parts(), b.parts()) {
            (Some((x, n)), Some((y, m))) if n == m && x != Scalar::Bool && y != Scalar::Bool => Ok(Ty::vec(promote(x, y), n)),
            _ => fail(pos, format!("{} 和 {} 类型不一样", a.glsl(), b.glsl())),
        }
    }

    fn member(&mut self, a: Ex, m: &Name, pos: Pos) -> Res<Ex> {
        if let Ty::Struct(s) = &a.ty {
            let Some(i) = s.fields.iter().position(|f| f.0 == *m) else { return fail(pos, format!("没有成员 {m}")) };
            let ty = s.fields[i].1.clone();
            let known = match &a.kind {
                ExKind::Const(v) => Some(v.clone()),
                ExKind::Var(v) => self.m.vars[*v as usize].constant.clone(),
                _ => None,
            };
            if let (Some(v), Some(size)) = (known, ty.count()) {
                let at: u32 = s.fields[..i].iter().filter_map(|f| f.1.count()).sum();
                return Ok(Ex::constant(ty, &v[at as usize..(at + size) as usize]));
            }
            return Ok(Ex { ty, kind: ExKind::Field(a.into(), i) });
        }
        let parts = swizzle(m).filter(|p| a.ty.parts().is_some_and(|(_, n)| p.iter().all(|i| *i < n)));
        match parts {
            Some(p) => Ok(Self::swizzled(a, p)),
            None => fail(pos, format!("{} 没有成员 {m}", a.ty.glsl())),
        }
    }

    fn unary(&mut self, op: &'static str, a: Ex, pos: Pos) -> Res<Ex> {
        let ok = match (op, &a.ty) {
            ("-" | "+", Ty::Mat(..)) => true,
            ("!", t) => *t == super::types::BOOL,
            ("~", t) => t.parts().is_some_and(|p| matches!(p.0, Scalar::Int | Scalar::Uint)),
            (_, t) => t.parts().is_some_and(|p| p.0 != Scalar::Bool),
        };
        if !ok {
            return fail(pos, format!("{op} 不能用在 {} 上", a.ty.glsl()));
        }
        if op == "+" {
            return Ok(a);
        }
        if let Some(v) = a.value() {
            return Ok(Ex::constant(a.ty.clone(), fold::unary(op, v)));
        }
        if let Ty::Mat(..) = a.ty {
            return self.per_column(a, None, pos, |c, _| {
                let ty = c.ty.clone();
                Ex { ty, kind: ExKind::Unary("-", c.into()) }
            });
        }
        // uint 取负：naga 不认，换成减法
        if op == "-" && a.ty.parts().is_some_and(|p| p.0 == Scalar::Uint) {
            return Ok(Self::binary_ex(a.ty.clone(), "-", Ex::zero(&a.ty), a));
        }
        Ok(Ex { ty: a.ty.clone(), kind: ExKind::Unary(op, a.into()) })
    }

    /// 矩阵逐列做。`b` 是同样大小的矩阵。
    fn per_column(&mut self, a: Ex, b: Option<Ex>, pos: Pos, f: impl Fn(Ex, Option<Ex>) -> Ex) -> Res<Ex> {
        let ty = a.ty.clone();
        let mut both = vec![a];
        both.extend(b);
        let both: Vec<Ex> = both.into_iter().map(|e| self.reuse(e)).collect();
        let mut cols = Vec::new();
        for c in 0..ty.len() as u8 {
            let x = self.column(&both[0], c, pos)?;
            let y = match both.get(1) {
                Some(b) => Some(self.column(b, c, pos)?),
                None => None,
            };
            cols.push(f(x, y));
        }
        Ok(Self::make(ty, cols))
    }

    fn binary(&mut self, op: &'static str, a: Ex, b: Ex, pos: Pos) -> Res<Ex> {
        let bad = |a: &Ty, b: &Ty| fail(pos, format!("{} {op} {} 类型不对", a.glsl(), b.glsl()));
        if op == "==" || op == "!=" {
            return self.equal(op, a, b, pos);
        }
        if op == "^^" {
            if a.ty != super::types::BOOL || b.ty != super::types::BOOL {
                return bad(&a.ty, &b.ty);
            }
            return Ok(Self::binary_ex(super::types::BOOL, "!=", a, b));
        }
        if matches!(a.ty, Ty::Mat(..)) || matches!(b.ty, Ty::Mat(..)) {
            return self.matrix(op, a, b, pos);
        }
        let (Some((x, n)), Some((y, m))) = (a.ty.parts(), b.ty.parts()) else { return bad(&a.ty, &b.ty) };
        let size = n.max(m);
        let sizes = n == m || n == 1 || m == 1;
        let integer = x != Scalar::Float && y != Scalar::Float;
        let ok = match op {
            "<" | ">" | "<=" | ">=" => size == 1,
            "%" | "&" | "|" | "^" => sizes && integer,
            "<<" | ">>" => integer && (n == m || m == 1),
            _ => sizes,
        };
        if !ok || x == Scalar::Bool || y == Scalar::Bool {
            return bad(&a.ty, &b.ty);
        }
        if op == "<<" || op == ">>" {
            // 右边一律 uint，naga 只认这个
            return Ok(Self::binary_ex(a.ty.clone(), op, a, Self::cast(b, Scalar::Uint, n)));
        }
        let s = promote(x, y);
        if matches!(op, "<" | ">" | "<=" | ">=") {
            return Ok(Self::binary_ex(super::types::BOOL, op, Self::cast(a, s, 1), Self::cast(b, s, 1)));
        }
        let ty = Ty::vec(s, size);
        // 向量乘标量有专门的指令，不用配开
        if op == "*" && s == Scalar::Float {
            return Ok(Self::binary_ex(ty, op, Self::cast(a, s, n), Self::cast(b, s, m)));
        }
        Ok(Self::binary_ex(ty, op, Self::cast(a, s, size), Self::cast(b, s, size)))
    }

    fn equal(&mut self, op: &'static str, a: Ex, b: Ex, pos: Pos) -> Res<Ex> {
        let ty = if a.ty == b.ty { a.ty.clone() } else { self.common(&a.ty, &b.ty, pos)? };
        let (a, b) = (self.coerce(a, &ty, pos)?, self.coerce(b, &ty, pos)?);
        let (join, each) = if op == "==" { ("&&", "equal") } else { ("||", "notEqual") };
        match &ty {
            Ty::Scalar(_) => return Ok(Self::binary_ex(super::types::BOOL, op, a, b)),
            Ty::Vec(_, n) => {
                let v = Self::call(Ty::Vec(Scalar::Bool, *n), each, vec![a, b]);
                return Ok(Self::call(super::types::BOOL, if op == "==" { "all" } else { "any" }, vec![v]));
            }
            Ty::Void | Ty::Sampler(_) | Ty::Image(..) => return fail(pos, format!("{} 不能比较", ty.glsl())),
            _ => {}
        }
        // 矩阵、数组、结构体逐个比
        let n = if let Ty::Struct(s) = &ty { s.fields.len() } else { ty.len() as usize };
        if n > 256 {
            return fail(pos, "比较的数组太长");
        }
        let (a, b) = (self.reuse(a), self.reuse(b));
        let mut all: Option<Ex> = None;
        for i in 0..n {
            let mut part = |e: &Ex| match &ty {
                Ty::Struct(s) => self.member(e.clone(), &s.fields[i].0, pos),
                _ => self.index(e.clone(), Ex::int(i as i32), pos),
            };
            let (x, y) = (part(&a)?, part(&b)?);
            let r = self.equal(op, x, y, pos)?;
            all = Some(match all {
                Some(p) => self.logical(join, p, r),
                None => r,
            });
        }
        match all {
            Some(e) => Ok(e),
            None => fail(pos, "空的结构体不能比较"),
        }
    }

    fn matrix(&mut self, op: &'static str, a: Ex, b: Ex, pos: Pos) -> Res<Ex> {
        let bad = |a: &Ty, b: &Ty| fail(pos, format!("{} {op} {} 类型不对", a.glsl(), b.glsl()));
        let float = |e: Ex| match e.ty.parts() {
            Some((s, n)) if s != Scalar::Bool => Self::cast(e, Scalar::Float, n),
            _ => e,
        };
        let (a, b) = (float(a), float(b));
        let vector = |r: u8| Ty::vec(Scalar::Float, r);
        if op == "*" {
            let ty = match (&a.ty, &b.ty) {
                (Ty::Mat(k, r), Ty::Mat(c, k2)) if k == k2 => Ty::Mat(*c, *r),
                (Ty::Mat(c, r), Ty::Vec(_, n)) if c == n => vector(*r),
                (Ty::Vec(_, n), Ty::Mat(c, r)) if r == n => vector(*c),
                (m @ Ty::Mat(..), t) | (t, m @ Ty::Mat(..)) if *t == FLOAT => m.clone(),
                _ => return bad(&a.ty, &b.ty),
            };
            if let (Some(x), Some(y)) = (a.value(), b.value()) {
                let scalar = a.ty == FLOAT || b.ty == FLOAT;
                let v = if scalar { fold::binary("*", x, y) } else { Some(fold::mat_mul(x, &a.ty, y, &b.ty)) };
                if let Some(v) = v {
                    return Ok(Ex::constant(ty, v));
                }
            }
            // naga 只认矩阵在左边的
            let (a, b) = if a.ty == FLOAT { (b, a) } else { (a, b) };
            return Ok(Ex { ty, kind: ExKind::Binary("*", a.into(), b.into()) });
        }
        if !matches!(op, "+" | "-" | "/") {
            return bad(&a.ty, &b.ty);
        }
        // 逐分量：标量先配成同样大小的列
        match (a.ty.clone(), b.ty.clone()) {
            (x @ Ty::Mat(..), y) if x == y => self.per_column(a, Some(b), pos, |x, y| {
                let ty = x.ty.clone();
                Self::binary_ex(ty.clone(), op, x, y.unwrap_or_else(|| Ex::zero(&ty)))
            }),
            (Ty::Mat(_, r), t) if t == FLOAT => {
                let s = self.reuse(b);
                self.per_column(a, None, pos, |x, _| Self::binary_ex(x.ty.clone(), op, x, Self::cast(s.clone(), Scalar::Float, r)))
            }
            (t, Ty::Mat(_, r)) if t == FLOAT => {
                let s = self.reuse(a);
                self.per_column(b, None, pos, |x, _| Self::binary_ex(x.ty.clone(), op, Self::cast(s.clone(), Scalar::Float, r), x))
            }
            (a, b) => bad(&a, &b),
        }
    }

    fn construct(&mut self, ty: Ty, args: Vec<Ex>, pos: Pos) -> Res<Ex> {
        let wrong = || fail(pos, format!("{} 的参数不对", ty.glsl()));
        match &ty {
            Ty::Array(t, n) => {
                if args.len() != *n as usize {
                    return fail(pos, format!("{} 要 {n} 个值，写了 {} 个", ty.glsl(), args.len()));
                }
                let mut args = args.into_iter().map(|a| self.coerce(a, t, pos)).collect::<Res<Vec<_>>>()?;
                // 数组的数组输出时摊平，要能逐个元素引用
                if matches!(**t, Ty::Array(..)) {
                    args = args.into_iter().map(|a| self.reuse(a)).collect();
                }
                Ok(Self::make(ty.clone(), args))
            }
            Ty::Struct(s) => {
                if args.len() != s.fields.len() {
                    return wrong();
                }
                let args = args.into_iter().zip(&s.fields).map(|(a, f)| self.coerce(a, &f.1, pos)).collect::<Res<Vec<_>>>()?;
                Ok(Self::make(ty.clone(), args))
            }
            Ty::Scalar(s) => match &args[..] {
                [a] => {
                    let a = match a.ty {
                        Ty::Mat(..) => self.column(&a.clone(), 0, pos)?,
                        _ => a.clone(),
                    };
                    if a.ty.parts().is_none() {
                        return wrong();
                    }
                    Ok(Self::cast(Self::component(&a, 0), *s, 1))
                }
                _ => wrong(),
            },
            Ty::Vec(s, n) => {
                if let [a] = &args[..]
                    && a.ty.is_scalar()
                {
                    return Ok(Self::cast(a.clone(), *s, *n));
                }
                Ok(Self::make(ty.clone(), self.pieces(args, *s, *n, true, pos)?))
            }
            Ty::Mat(c, r) => {
                if let [a] = &args[..] {
                    if let Ty::Mat(ac, ar) = a.ty {
                        if ac == *c && ar == *r {
                            return Ok(a.clone());
                        }
                        // 从别的大小的矩阵来：重叠的部分照抄，其余是单位阵
                        let a = self.reuse(a.clone());
                        let mut cols = Vec::new();
                        for i in 0..*c {
                            let unit = |j: u8| Ex::float((i == j) as u8 as f32);
                            if i >= ac {
                                cols.push(Self::make(Ty::Vec(Scalar::Float, *r), (0..*r).map(unit).collect()));
                                continue;
                            }
                            let col = self.column(&a, i, pos)?;
                            let mut parts = vec![Self::swizzled(col, (0..ar.min(*r)).collect())];
                            parts.extend((ar..*r).map(unit));
                            cols.push(if parts.len() == 1 { parts.remove(0) } else { Self::make(Ty::Vec(Scalar::Float, *r), parts) });
                        }
                        return Ok(Self::make(ty.clone(), cols));
                    }
                    if a.ty.is_scalar() {
                        let a = self.reuse(Self::cast(a.clone(), Scalar::Float, 1));
                        let cell = |i: u8, j: u8| if i == j { a.clone() } else { Ex::float(0.0) };
                        let cols = (0..*c).map(|i| Self::make(Ty::Vec(Scalar::Float, *r), (0..*r).map(|j| cell(i, j)).collect()));
                        return Ok(Self::make(ty.clone(), cols.collect()));
                    }
                }
                // 按列的向量正好的直接用，否则拆成分量重新分
                let column = Ty::Vec(Scalar::Float, *r);
                if args.len() == *c as usize && args.iter().all(|a| a.ty.parts().is_some_and(|p| p.1 == *r)) {
                    let cols = args.into_iter().map(|a| Self::cast(a, Scalar::Float, *r)).collect();
                    return Ok(Self::make(ty.clone(), cols));
                }
                let cells = self.pieces(args, Scalar::Float, *c * *r, false, pos)?;
                let mut flat = Vec::new();
                for p in cells {
                    let n = p.ty.parts().map_or(1, |p| p.1);
                    let p = if n > 1 { self.reuse(p) } else { p };
                    flat.extend((0..n).map(|i| Self::component(&p, i)));
                }
                Ok(Self::make(ty.clone(), flat.chunks(*r as usize).map(|c| Self::make(column.clone(), c.to_vec())).collect()))
            }
            Ty::Void | Ty::Sampler(_) | Ty::Image(..) => wrong(),
        }
    }

    /// 凑够 `n` 个分量；最后一个参数多出来的去掉（矩阵不许多）。
    fn pieces(&mut self, args: Vec<Ex>, s: Scalar, n: u8, spare: bool, pos: Pos) -> Res<Vec<Ex>> {
        let mut out = Vec::new();
        let mut left = n;
        for a in args {
            let cols = match a.ty {
                Ty::Mat(c, _) => {
                    let a = self.reuse(a);
                    (0..c).map(|i| self.column(&a, i, pos)).collect::<Res<Vec<_>>>()?
                }
                _ => vec![a],
            };
            for a in cols {
                let Some((_, have)) = a.ty.parts() else { return fail(pos, format!("{} 不能用来构造", a.ty.glsl())) };
                if left == 0 || (have > left && !spare) {
                    return if left == 0 && spare && matches!(a.ty, Ty::Vec(..)) { Ok(out) } else { fail(pos, "构造的参数太多") };
                }
                let take = have.min(left);
                left -= take;
                out.push(Self::cast(Self::swizzled(a, (0..take).collect()), s, take));
            }
        }
        if left > 0 { fail(pos, "构造的参数不够") } else { Ok(out) }
    }

    // ───────────────────────── 赋值 ─────────────────────────

    /// 可以写的地方。下标只算一次。
    fn place(&mut self, e: &Expr) -> Res<Ex> {
        self.nested(e.pos, |l| l.place_inner(e))
    }

    fn place_inner(&mut self, e: &Expr) -> Res<Ex> {
        let r = match &e.kind {
            Kind::Index(a, i) => match self.builtin_array(a, i)? {
                Some(e) => e,
                None => {
                    let a = self.place(a)?;
                    let (i, code) = self.capture(|l| l.ex(i))?;
                    let mut a = a;
                    if !code.is_empty() {
                        self.freeze(&mut a);
                        code.into_iter().for_each(|s| self.emit(s));
                    }
                    self.index(a, i, e.pos)?
                }
            },
            Kind::Member(a, m) => {
                let a = self.place(a)?;
                self.member(a, m, e.pos)?
            }
            Kind::Name(_) => self.ex(e)?,
            _ => return fail(e.pos, "这里不能赋值"),
        };
        let mut root = &r;
        while let ExKind::Index(a, _) | ExKind::Field(a, _) | ExKind::Swizzle(a, _) = &root.kind {
            root = a;
        }
        match root.kind {
            ExKind::Var(v) if self.m.vars[v as usize].writable => {
                self.ctx.impure |= !self.m.vars[v as usize].local;
                Ok(r)
            }
            _ => fail(e.pos, "这里不能赋值：是常量、uniform 或者输入"),
        }
    }

    /// 把动态的下标存起来，后面的语句再改也不影响。
    fn freeze(&mut self, e: &mut Ex) {
        match &mut e.kind {
            ExKind::Index(a, i) => {
                self.freeze(a);
                if i.value().is_none() {
                    **i = self.spill((**i).clone());
                }
            }
            ExKind::Field(a, _) | ExKind::Swizzle(a, _) => self.freeze(a),
            _ => {}
        }
    }

    fn store(&mut self, to: &Ex, value: Ex, pos: Pos) -> Res<()> {
        let value = self.coerce(value, &to.ty, pos)?;
        if let ExKind::Swizzle(base, parts) = &to.kind
            && parts.len() > 1
        {
            if (1..parts.len()).any(|i| parts[..i].contains(&parts[i])) {
                return fail(pos, "赋值的分量重复了");
            }
            let v = self.reuse_for(value, base);
            for (i, p) in parts.iter().enumerate() {
                self.emit(St::Assign(Self::component(base, *p), Self::component(&v, i as u8)));
            }
            return Ok(());
        }
        self.emit(St::Assign(to.clone(), value));
        Ok(())
    }

    /// 分几次写时，值里要是读着被写的变量就先存起来。
    fn reuse_for(&mut self, v: Ex, _to: &Ex) -> Ex {
        if v.value().is_some() { v } else { self.spill(v) }
    }

    fn assign(&mut self, op: &'static str, a: &Expr, b: &Expr, pos: Pos) -> Res<Ex> {
        let mut to = self.place(a)?;
        let (v, code) = self.capture(|l| l.ex(b))?;
        // `a[i++] += …`：下标里的副作用在 place 里已经做完，这里的下标是存好的值
        let old = if !code.is_empty() {
            self.freeze(&mut to);
            let old = if op.is_empty() { None } else { Some(self.spill(to.clone())) };
            code.into_iter().for_each(|s| self.emit(s));
            old
        } else {
            None
        };
        let v = if op.is_empty() { v } else { self.binary(op, old.unwrap_or_else(|| to.clone()), v, pos)? };
        self.store(&to, v, pos)?;
        Ok(to)
    }

    fn step(&mut self, op: &'static str, to: Ex, pos: Pos) -> Res<()> {
        let v = self.binary(if op == "++" { "+" } else { "-" }, to.clone(), Ex::int(1), pos)?;
        self.store(&to, v, pos)
    }

    /// 只要副作用，不要值。
    fn effect(&mut self, e: &Expr) -> Res<()> {
        match &e.kind {
            Kind::Step(op, _, a) => {
                let to = self.place(a)?;
                self.step(op, to, e.pos)
            }
            Kind::Comma(v) => v.iter().try_for_each(|e| self.effect(e)),
            _ => self.ex(e).map(drop),
        }
    }

    // ───────────────────────── 调用 ─────────────────────────

    fn call_named(&mut self, name: &Name, args: &[Expr], pos: Pos) -> Res<Ex> {
        if let Some(i) = self.structs.get(name).copied()
            && !self.funcs.contains_key(name)
        {
            let ty = Ty::Struct(self.struct_type(i)?);
            let args = self.many(&args.iter().collect::<Vec<_>>())?;
            return self.construct(ty, args, pos);
        }
        if let Some(list) = self.funcs.get(name).cloned()
            && let Some(e) = self.call_user(&list, args, pos)?
        {
            return Ok(e);
        }
        if &**name == "modf" && args.len() == 2 {
            let x = self.ex(&args[0])?;
            let Some((_, n)) = x.ty.parts() else { return fail(pos, "modf 的参数不对") };
            let x = self.spill(Self::cast(x, Scalar::Float, n));
            let to = self.place(&args[1])?;
            let whole = self.spill(Self::call(x.ty.clone(), "trunc", vec![x.clone()]));
            self.store(&to, whole.clone(), pos)?;
            return Ok(Self::binary_ex(x.ty.clone(), "-", x, whole));
        }
        if let Some((f, n)) = ATOMICS.iter().find(|a| a.0.strip_prefix("imageA").is_some_and(|r| name.strip_prefix('a') == Some(r))) {
            return self.atomic(f, *n, args, pos);
        }
        let compute = self.setup.stage == Stage::Compute;
        let args = self.many(&args.iter().collect::<Vec<_>>())?;
        if name.starts_with("image")
            && let Some(e) = self.image_call(name, &args, pos)?
        {
            return Ok(e);
        }
        if compute && let Some(e) = self.compute_call(name, &args, pos)? {
            return Ok(e);
        }
        if let Some(e) = self.texture_call(name, &args, pos)? {
            return Ok(e);
        }
        self.math(name, args, pos)
    }

    /// `atomicAdd` 一类，改的是 SSBO 或者 `shared` 里的一个整数。`f` 是对应的图像那个的名字。
    fn atomic(&mut self, f: &'static str, n: usize, args: &[Expr], pos: Pos) -> Res<Ex> {
        let name = match f {
            "imageAtomicAdd" => "atomicAdd",
            "imageAtomicMin" => "atomicMin",
            "imageAtomicMax" => "atomicMax",
            "imageAtomicAnd" => "atomicAnd",
            "imageAtomicOr" => "atomicOr",
            "imageAtomicXor" => "atomicXor",
            "imageAtomicExchange" => "atomicExchange",
            _ => "atomicCompSwap",
        };
        let Some((to, data)) = args.split_first().filter(|a| a.1.len() == n) else { return fail(pos, format!("{name} 的参数不对")) };
        let mut to = self.place(to)?;
        self.freeze(&mut to);
        let mut root = &to;
        while let ExKind::Index(a, _) | ExKind::Field(a, _) | ExKind::Swizzle(a, _) = &root.kind {
            root = a;
        }
        let shared = matches!(root.kind, ExKind::Var(v) if self.m.shared.contains(&v) || self.m.buffers.iter().any(|b| b.var == v));
        if !shared || !matches!(to.ty, Ty::Scalar(Scalar::Int | Scalar::Uint)) {
            return fail(pos, format!("{name} 的第一个参数要是 buffer 或 shared 里的整数"));
        }
        let ty = to.ty.clone();
        let mut list = vec![to];
        for d in self.many(&data.iter().collect::<Vec<_>>())? {
            list.push(self.coerce(d, &ty, pos)?);
        }
        self.ctx.impure = true;
        self.m.atomics = true;
        // 有副作用，只能执行一次
        Ok(self.spill(Ex { ty, kind: ExKind::Builtin(name, list) }))
    }

    /// 读写图像。
    fn image_call(&mut self, name: &str, args: &[Ex], pos: Pos) -> Res<Option<Ex>> {
        let Some((Ex { ty: Ty::Image(kind, dim), kind: ExKind::Image(i) }, rest)) = args.split_first() else {
            return fail(pos, format!("{name} 的第一个参数要是图像"));
        };
        let (kind, dim) = (*kind, *dim);
        let texel = Ty::Vec(kind, 4);
        let whole = |n: u8| if n == 1 { Ty::Scalar(Scalar::Int) } else { Ty::Vec(Scalar::Int, n) };
        let at = |e: &Ex| match e.ty.parts() {
            Some((Scalar::Int | Scalar::Uint, n)) if n == dim => Ok(Self::cast(e.clone(), Scalar::Int, dim)),
            _ => fail(pos, format!("{name} 的坐标类型 {} 不对", e.ty.glsl())),
        };
        let image = args[0].clone();
        let (ty, f, list) = match (name, rest) {
            ("imageSize", []) => (whole(dim), "imageSize", vec![image]),
            ("imageLoad", [p]) => (texel, "imageLoad", vec![image, at(p)?]),
            ("imageStore", [p, v]) => {
                let v = self.coerce(v.clone(), &texel, pos)?;
                let e = Ex { ty: Ty::Void, kind: ExKind::Builtin("imageStore", vec![image, at(p)?, v]) };
                self.ctx.impure = true;
                self.emit(St::Expr(e));
                return Ok(Some(Ex { ty: Ty::Void, kind: ExKind::Const([].into()) }));
            }
            (_, [p, data @ ..]) => {
                let Some((f, n)) = ATOMICS.iter().find(|a| a.0 == name) else { return unsupported(pos, format!("函数 {name}")) };
                let own = &self.m.images[*i as usize].name;
                // GLSL 的规定：只有这两种格式能用
                if !self.setup.images.get(own).is_some_and(|i| ["R32I", "R32UI"].contains(&&*i.format)) {
                    return fail(pos, format!("{name} 用在了 {own} 上，它的格式不是 r32i、r32ui"));
                }
                if data.len() != *n {
                    return fail(pos, format!("{name} 的参数不对"));
                }
                let mut list = vec![image, at(p)?];
                for d in data {
                    list.push(self.coerce(d.clone(), &Ty::Scalar(kind), pos)?);
                }
                self.ctx.impure = true;
                self.m.atomics = true;
                // 有副作用，只能执行一次
                return Ok(Some(self.spill(Ex { ty: Ty::Scalar(kind), kind: ExKind::Builtin(f, list) })));
            }
            _ => return fail(pos, format!("{name} 的参数不对")),
        };
        Ok(Some(Ex { ty, kind: ExKind::Builtin(f, list) }))
    }

    /// 只有计算着色器里有的函数：屏障。
    fn compute_call(&mut self, name: &str, args: &[Ex], pos: Pos) -> Res<Option<Ex>> {
        let done = Ex { ty: Ty::Void, kind: ExKind::Const([].into()) };
        let f = match (name, args.len()) {
            ("barrier", 0) => "barrier",
            ("memoryBarrier" | "memoryBarrierShared" | "memoryBarrierImage" | "memoryBarrierBuffer" | "groupMemoryBarrier", 0) => {
                self.m.memory = true;
                "iris_memory"
            }
            _ => return Ok(None),
        };
        self.ctx.impure = true;
        self.emit(St::Expr(Ex { ty: Ty::Void, kind: ExKind::Builtin(f, vec![]) }));
        Ok(Some(done))
    }

    /// 参数和形参差几次转换；对不上给 `None`。`out` 的方向反过来。
    fn distance(&mut self, f: usize, args: &[Ty]) -> Res<Option<u32>> {
        let f = &self.unit.functions[f];
        if f.params.len() != args.len() {
            return Ok(None);
        }
        let mut n = 0;
        for (p, a) in f.params.iter().zip(args) {
            let want = self.ty(&p.ty)?;
            if want == *a {
                continue;
            }
            let ok = |from: &Ty, to: &Ty| Self::implicit(&Ex { ty: from.clone(), kind: ExKind::Var(0) }, to).is_some();
            let fits = match p.storage {
                Storage::Out => ok(&want, a),
                Storage::InOut => false,
                _ => ok(a, &want),
            };
            if !fits {
                return Ok(None);
            }
            n += 1;
        }
        Ok(Some(n))
    }

    fn call_user(&mut self, list: &[usize], args: &[Expr], pos: Pos) -> Res<Option<Ex>> {
        // 选重载只看类型，不留下语句
        let mut types: Vec<Ty> = Vec::new();
        for a in args {
            // 一层套一层的调用不记下来就要算 2^层数 遍
            let key: *const Expr = a;
            let ty = match self.types.get(&key) {
                Some(t) => t.clone(),
                None => self.capture(|l| l.ex(a))?.0.ty,
            };
            self.types.insert(key, ty.clone());
            types.push(ty);
        }
        let mut best: Option<(u32, usize)> = None;
        for f in list {
            if let Some(d) = self.distance(*f, &types)?
                && best.is_none_or(|b| d < b.0)
            {
                best = Some((d, *f));
            }
        }
        let Some((_, index)) = best else {
            // 内置函数也许对得上
            let f = &self.unit.functions[list[0]].name;
            if is_builtin_function(f) {
                return Ok(None);
            }
            let types: Vec<String> = types.iter().map(Ty::glsl).collect();
            return fail(pos, format!("没有对得上的 {f}({})", types.join(", ")));
        };
        let f = &self.unit.functions[index];
        let mut values: Vec<Ex> = Vec::new();
        let mut samplers = Vec::new();
        // 写回去的地方：值里的下标、目标、临时变量
        let mut back: Vec<(Ex, Ex)> = Vec::new();
        for (p, a) in f.params.iter().zip(args) {
            let want = self.ty(&p.ty)?;
            let out = matches!(p.storage, Storage::Out | Storage::InOut);
            let ((v, target), code) = self.capture(|l| {
                if !out {
                    let v = l.ex(a)?;
                    return Ok((l.coerce(v, &want, a.pos)?, None));
                }
                let mut to = l.place(a)?;
                // 函数里可能改到下标里的变量，先定下来
                l.freeze(&mut to);
                Ok((to.clone(), Some(to)))
            })?;
            self.settle(&mut values, code);
            match target {
                None => match v.kind {
                    ExKind::Sampler(s) => samplers.push(s),
                    ExKind::Image(i) => samplers.push(i | IMAGE),
                    _ => values.push(v),
                },
                Some(to) => {
                    // 进来复制、出去写回，不是引用
                    let init = (p.storage == Storage::InOut).then(|| v.clone());
                    let t = self.new_var("t", want, true);
                    self.emit(St::Decl(t, init));
                    let t = self.var(t);
                    back.push((to, t.clone()));
                    values.push(t);
                }
            }
        }
        let id = self.instance(index, samplers, pos)?;
        let ty = self.m.funcs[id as usize].ret.clone();
        let call = Ex { ty: ty.clone(), kind: ExKind::Call(id, values) };
        let impure = self.impure.contains(&id);
        self.ctx.impure |= impure;
        if !impure && back.is_empty() && ty != Ty::Void {
            return Ok(Some(call));
        }
        let r = if ty == Ty::Void {
            self.emit(St::Expr(call));
            Ex { ty, kind: ExKind::Const([].into()) }
        } else {
            self.spill(call)
        };
        for (to, t) in back {
            // out 的类型可能比目标窄
            self.store(&to, t, pos)?;
        }
        Ok(Some(r))
    }

    /// 函数配上具体的采样器。
    fn instance(&mut self, index: usize, samplers: Vec<u32>, pos: Pos) -> Res<u32> {
        let key = (index, samplers);
        match self.instances.get(&key) {
            Some(Some(id)) => return Ok(*id),
            Some(None) => return fail(pos, format!("函数 {} 递归了", self.unit.functions[index].name)),
            None => {}
        }
        if self.instances.len() > 20_000 {
            return fail(pos, "函数太多");
        }
        self.instances.insert(key.clone(), None);
        let f = &self.unit.functions[index];
        let ret = self.ty(&f.ret)?;
        let saved = std::mem::replace(&mut self.ctx, Ctx::new(ret.clone()));
        let r = self.deeper(pos, |l| l.function(f, &key.1));
        let ctx = std::mem::replace(&mut self.ctx, saved);
        let params = r?;
        let mut body = ctx.code.concat();
        if ret != Ty::Void && !matches!(body.last(), Some(St::Return(_) | St::Discard)) {
            body.push(St::Return(Some(Ex::zero(&ret))));
        }
        let name = self.name(&f.name);
        self.m.funcs.push(Func { name, ret, params, body });
        let id = self.m.funcs.len() as u32 - 1;
        if ctx.impure {
            self.impure.insert(id);
        }
        self.instances.insert(key, Some(id));
        Ok(id)
    }

    fn function(&mut self, f: &Function, samplers: &[u32]) -> Res<Vec<(VarId, &'static str)>> {
        let mut params = Vec::new();
        let mut samplers = samplers.iter();
        for p in &f.params {
            let ty = self.ty(&p.ty)?;
            let bind = if let Ty::Sampler(_) | Ty::Image(..) = ty {
                match samplers.next() {
                    Some(s) if s & IMAGE != 0 => Binding::Image(s & !IMAGE),
                    Some(s) => Binding::Sampler(*s),
                    None => return fail(f.pos, "采样器参数对不上"),
                }
            } else {
                let v = self.new_var(&p.name, ty, true);
                let how = match p.storage {
                    Storage::Out => "out ",
                    Storage::InOut => "inout ",
                    _ => "",
                };
                params.push((v, how));
                Binding::Var(v)
            };
            if let Some(s) = self.ctx.scopes.last_mut() {
                s.insert(p.name.clone(), bind);
            }
        }
        self.scoped(|l| l.stmts(&f.body))?;
        Ok(params)
    }

    // ───────────────────────── 贴图 ─────────────────────────

    fn texture_call(&mut self, name: &str, args: &[Ex], pos: Pos) -> Res<Option<Ex>> {
        let base = ["ARB", "EXT"].iter().find_map(|s| name.strip_suffix(s)).unwrap_or(name);
        let dims = ["1DArray", "2DArray", "2DRect", "1D", "2D", "3D", "Cube"];
        let strip = |s: &'_ str| -> String { dims.iter().find_map(|d| s.strip_prefix(d)).unwrap_or(s).to_string() };
        let (kind, rest) = if let Some(r) = base.strip_prefix("texelFetch") {
            ("fetch", strip(r))
        } else if let Some(r) = base.strip_prefix("textureSize") {
            ("size", strip(r))
        } else if let Some(r) = base.strip_prefix("textureGather") {
            ("gather", r.to_string())
        } else if let Some(r) = base.strip_prefix("textureQuery") {
            ("query", r.to_string())
        } else if let Some(r) = base.strip_prefix("texture") {
            ("sample", strip(r))
        } else if let Some(r) = base.strip_prefix("shadow") {
            ("shadow", strip(r))
        } else {
            return Ok(None);
        };
        let mut rest = rest.as_str();
        let mut take = |s: &str| match rest.strip_prefix(s) {
            Some(r) => {
                rest = r;
                true
            }
            None => false,
        };
        let (proj, lod, grad, offset) = (take("Proj"), take("Lod"), take("Grad"), take("Offset"));
        if kind == "query" || !rest.is_empty() {
            return if kind == "query" { unsupported(pos, name.to_string()) } else { Ok(None) };
        }
        let Some((Ex { kind: ExKind::Sampler(s), ty: Ty::Sampler(t) }, args)) = args.split_first() else {
            return fail(pos, format!("{name} 的第一个参数要是采样器"));
        };
        let (s, t) = (*s, *t);
        let depth = !t.shadow && t.kind == Scalar::Float && {
            let n = self.m.samplers[s as usize].name.clone();
            // 全屏程序里 depthtex0 和 gdepthtex 是同一张，顶掉一个就是顶掉两个
            let own = self.setup.overridden.contains(&n)
                || (self.setup.family == Family::Fullscreen
                    && matches!(&*n, "depthtex0" | "gdepthtex")
                    && ["depthtex0", "gdepthtex"].iter().any(|n| self.setup.overridden.contains(*n)));
            DEPTH_SAMPLERS.contains(&&*n) && !own
        };
        let float = Scalar::Float;
        let size = if t.dim == 6 { 3 } else { t.dim as u8 };
        // 坐标有几个分量；阴影比较的参考值跟在后面，一维的中间空一个
        let coord = size + t.array as u8;
        let full = if t.shadow { (coord + 1).max(3) } else { coord };
        let vec4 = Ty::Vec(t.kind, 4);
        let mut args = args.iter().cloned();
        let mut need = |what: &str| args.next().map_or_else(|| fail(pos, format!("{name} 少了参数：{what}")), Ok);
        let as_float = |e: Ex, n: u8| match e.ty.parts() {
            Some((_, m)) if m == n => Ok(Self::cast(e, float, n)),
            _ => fail(pos, format!("{name} 的参数类型 {} 不对", e.ty.glsl())),
        };
        let as_int = |e: Ex, n: u8| match e.ty.parts() {
            Some((s, m)) if m == n && s != float => Ok(Self::cast(e, Scalar::Int, n)),
            _ => fail(pos, format!("{name} 的参数类型 {} 不对", e.ty.glsl())),
        };
        let constant = |e: Ex| if e.value().is_some() { Ok(e) } else { fail(pos, format!("{name} 的偏移要是常量")) };
        let read = |e: Ex| {
            if !depth {
                return e;
            }
            // 深度图近处是 1，包以为近处是 0
            let one = Ex::float(1.0);
            let v = Self::binary_ex(FLOAT, "-", one, Self::component(&e, 0));
            Ex { ty: e.ty.clone(), kind: ExKind::Make(vec![v]) }
        };
        let e = match kind {
            "size" => {
                let lod = match need("级别") {
                    Ok(l) => as_int(l, 1)?,
                    Err(_) => Ex::int(0),
                };
                let n = if t.dim == 6 { 2 } else { size } + t.array as u8;
                Ex { ty: Ty::vec(Scalar::Int, n), kind: ExKind::Texture("textureSize", s, vec![lod]) }
            }
            "fetch" => {
                let mut p = as_int(need("坐标")?, coord)?;
                let lod = match need("级别") {
                    Ok(l) => as_int(l, 1)?,
                    Err(_) => Ex::int(0),
                };
                if offset {
                    let o = as_int(need("偏移")?, size)?;
                    p = Self::binary_ex(p.ty.clone(), "+", p, o);
                }
                if !depth || size != 2 || t.array {
                    return Ok(Some(read(Ex { ty: vec4, kind: ExKind::Texture("texelFetch", s, vec![p, lod]) })));
                }
                // 画外的在 OpenGL 里读出来是 0，包靠它不把画外的算进来；直接换算会变成 1，像天空那么远
                let (p, lod) = (self.reuse(p), self.reuse(lod));
                let whole = Ex { ty: Ty::vec(Scalar::Int, 2), kind: ExKind::Texture("textureSize", s, vec![lod.clone()]) };
                let part = |e: &Ex, i| Self::cast(Self::component(e, i), Scalar::Uint, 1);
                let [x, y] = [0, 1].map(|i| Self::binary_ex(super::types::BOOL, "<", part(&p, i), part(&whole, i)));
                let inside = Self::cast(Self::binary_ex(super::types::BOOL, "&&", x, y), float, 4);
                let e = read(Ex { ty: vec4.clone(), kind: ExKind::Texture("texelFetch", s, vec![p, lod]) });
                Self::binary_ex(vec4, "*", e, inside)
            }
            "gather" => {
                let p = as_float(need("坐标")?, coord)?;
                let mut args = vec![p];
                if t.shadow {
                    args.push(as_float(need("参考值")?, 1)?);
                }
                let shift = if offset {
                    let o = constant(as_int(need("偏移")?, 2)?)?;
                    o.value().map(|v| [v[0].int() as i32, v[1].int() as i32])
                } else {
                    None
                };
                let component = match need("分量") {
                    Ok(c) if !t.shadow => constant(as_int(c, 1)?)?.value().map_or(0, |v| v[0].int()),
                    _ => 0,
                };
                if !(0..4).contains(&component) || t.dim == 3 || t.array || t.dim == 1 {
                    return fail(pos, format!("{name} 的参数不对"));
                }
                let g = Gather { sampler: s, component: component as u8, offset: shift };
                let id = self.m.gathers.iter().position(|x| *x == g).unwrap_or_else(|| {
                    self.m.gathers.push(g);
                    self.m.gathers.len() - 1
                });
                let e = Ex { ty: vec4.clone(), kind: ExKind::Gather(id as u32, args) };
                if depth { Self::binary_ex(vec4.clone(), "-", Self::cast(Ex::float(1.0), float, 4), e) } else { e }
            }
            _ => {
                let p = need("坐标")?;
                let p = if proj {
                    let Some((_, n)) = p.ty.parts().filter(|p| p.1 > full) else { return fail(pos, format!("{name} 的坐标不对")) };
                    let p = self.reuse(Self::cast(p, float, n));
                    let w = Self::cast(Self::component(&p, n - 1), float, full);
                    Self::binary_ex(Ty::vec(float, full), "/", Self::swizzled(p, (0..full).collect()), w)
                } else {
                    as_float(p, full)?
                };
                let mut out = vec![p];
                let fragment = self.setup.stage == Stage::Fragment;
                let mut f = "texture";
                if lod {
                    f = "textureLod";
                    out.push(as_float(need("级别")?, 1)?);
                } else if grad {
                    f = "textureGrad";
                    out.push(as_float(need("导数")?, size)?);
                    out.push(as_float(need("导数")?, size)?);
                }
                if offset {
                    out.push(constant(as_int(need("偏移")?, size)?)?);
                }
                if !lod && !grad {
                    let bias = need("偏置").ok();
                    if !fragment {
                        // 顶点着色器里没有导数，读第 0 级
                        f = "textureLod";
                        out.insert(1, Ex::float(0.0));
                    } else if let Some(b) = bias.filter(|_| !t.shadow) {
                        out.push(as_float(b, 1)?);
                    }
                }
                let f = match (f, offset) {
                    ("texture", true) => "textureOffset",
                    ("textureLod", true) => "textureLodOffset",
                    ("textureGrad", true) => "textureGradOffset",
                    (f, _) => f,
                };
                if t.shadow {
                    let e = Ex { ty: FLOAT, kind: ExKind::Texture(f, s, out) };
                    // 老函数返回 vec4
                    if kind == "shadow" { Self::cast(e, float, 4) } else { e }
                } else {
                    read(Ex { ty: vec4, kind: ExKind::Texture(f, s, out) })
                }
            }
        };
        Ok(Some(e))
    }

    // ───────────────────────── 内置函数 ─────────────────────────

    fn math(&mut self, name: &str, args: Vec<Ex>, pos: Pos) -> Res<Ex> {
        use Scalar::*;
        let wrong = |args: &[Ex]| {
            let types: Vec<String> = args.iter().map(|a| a.ty.glsl()).collect();
            fail(pos, format!("没有函数 {name}({})", types.join(", ")))
        };
        // 翻译器和 Iris 自己的几个
        match (name, args.len()) {
            ("ftransform", 0) => return self.snippet("gl_ModelViewProjectionMatrix * gl_Vertex"),
            ("EmitVertex" | "EndPrimitive", 0) if self.setup.stage == Stage::Geometry => {
                self.ctx.impure = true;
                let e = Ex { ty: Ty::Void, kind: ExKind::Builtin(if name == "EmitVertex" { "iris_emit" } else { "EndPrimitive" }, vec![]) };
                self.emit(St::Expr(e.clone()));
                return Ok(e);
            }
            ("dh_hasTexture" | "mc_hasGlint", 0) => return Ok(Ex::constant(super::types::BOOL, [C::B(false)])),
            ("dh_sampleTexture", 0) => return self.snippet("vec4(1.0)"),
            ("mc_sampleGlint", 0) => return self.snippet("vec3(0.0)"),
            _ => {}
        }
        let Some(f) = FUNCTIONS.iter().find(|f| f.0 == name) else {
            return if is_builtin_function(name) { unsupported(pos, format!("函数 {name}")) } else { fail(pos, format!("没有函数 {name}")) };
        };
        let (name, class) = *f;
        let parts: Vec<(Scalar, u8)> = args.iter().map(|a| a.ty.parts().unwrap_or((Bool, 0))).collect();
        let size = parts.iter().map(|p| p.1).max().unwrap_or(0);
        // 大小一样，或者是标量
        let sizes = !parts.is_empty() && parts.iter().all(|p| p.1 == size || p.1 == 1);
        let numeric = sizes && parts.iter().all(|p| p.0 != Bool);
        let all = |s: Scalar, args: Vec<Ex>| -> Vec<Ex> { args.into_iter().map(|a| Self::cast(a, s, size)).collect() };
        let count = args.len();
        let vec = |s: Scalar| Ty::vec(s, size);
        Ok(match class {
            // 逐分量，都转成 float
            Class::Float(lo, hi) => {
                if !numeric || count < lo || count > hi {
                    return wrong(&args);
                }
                let args = all(Float, args);
                match name {
                    // 顶点着色器里没有导数
                    n if n.starts_with("dFd") || n.starts_with("fwidth") => {
                        if self.setup.stage == Stage::Vertex { Ex::zero(&vec(Float)) } else { Self::call(vec(Float), name, args) }
                    }
                    "fract" => match self.sine_hash(&args[0]) {
                        Some(e) => e,
                        None => Self::call(vec(Float), name, args),
                    },
                    _ => Self::call(vec(Float), name, args),
                }
            }
            // 逐分量，整数也行
            Class::Any(n) => {
                if name == "mix" && count == 3 && parts[2].0 == Bool {
                    return self.mix_bool(args, pos);
                }
                if !numeric || count != n {
                    return wrong(&args);
                }
                let s = parts.iter().map(|p| p.0).max().unwrap_or(Float);
                let s = if name == "mix" { Float } else { s };
                // uint 的 abs、sign 没有
                let s = if matches!(name, "abs" | "sign") && s == Uint { Int } else { s };
                Self::call(vec(s), name, all(s, args))
            }
            Class::Reduce(n) => {
                if !numeric || count != n {
                    return wrong(&args);
                }
                Self::call(FLOAT, name, all(Float, args))
            }
            Class::Compare => {
                if !sizes || count != 2 || size < 2 || (parts[0].0 == Bool) != (parts[1].0 == Bool) {
                    return wrong(&args);
                }
                let s = promote(parts[0].0, parts[1].0);
                Self::call(vec(Bool), name, all(s, args))
            }
            Class::Bools => {
                if count != 1 || parts[0].0 != Bool || size < 2 {
                    return wrong(&args);
                }
                let ty = if name == "not" { vec(Bool) } else { super::types::BOOL };
                Self::call(ty, name, args)
            }
            Class::Bits(from, to) => {
                let same = count == 1 && size > 0 && (parts[0].0 == from || (parts[0].0 < from && parts[0].0 != Bool));
                if !same {
                    return wrong(&args);
                }
                Self::call(vec(to), name, all(from, args))
            }
            Class::Pack(from, to) => {
                let (Some(from), Some(to)) = (Ty::builtin(from), Ty::builtin(to)) else { return wrong(&args) };
                if count != 1 {
                    return wrong(&args);
                }
                let a = self.coerce(args[0].clone(), &from, pos)?;
                Self::call(to, name, vec![a])
            }
            Class::Special => match (name, &args[..]) {
                ("isnan" | "isinf", [a]) if numeric => {
                    // naga 的前端没有这两个，看位
                    let bits = Self::call(vec(Uint), "floatBitsToUint", vec![Self::cast(a.clone(), Float, size)]);
                    let mask = Self::cast(Ex::constant(UINT, [C::U(0x7fff_ffff)]), Uint, size);
                    let inf = Self::cast(Ex::constant(UINT, [C::U(0x7f80_0000)]), Uint, size);
                    let low = Self::binary_ex(vec(Uint), "&", bits, mask);
                    match (name, size) {
                        ("isnan", 1) => Self::binary_ex(vec(Bool), ">", low, inf),
                        ("isnan", _) => Self::call(vec(Bool), "greaterThan", vec![low, inf]),
                        (_, 1) => Self::binary_ex(vec(Bool), "==", low, inf),
                        _ => Self::call(vec(Bool), "equal", vec![low, inf]),
                    }
                }
                ("fma", [..]) if numeric && count == 3 => {
                    let v = all(Float, args);
                    let p = Self::binary_ex(vec(Float), "*", v[0].clone(), v[1].clone());
                    Self::binary_ex(vec(Float), "+", p, v[2].clone())
                }
                ("ldexp", [x, e]) if numeric => {
                    let p = Self::call(vec(Float), "exp2", vec![Self::cast(e.clone(), Float, size)]);
                    Self::binary_ex(vec(Float), "*", Self::cast(x.clone(), Float, size), p)
                }
                ("refract", [i, n, eta]) if numeric && parts[2].1 == 1 => {
                    let args = vec![Self::cast(i.clone(), Float, size), Self::cast(n.clone(), Float, size), Self::cast(eta.clone(), Float, 1)];
                    Self::call(vec(Float), name, args)
                }
                ("cross", [..]) if numeric && size == 3 && count == 2 => Self::call(vec(Float), name, all(Float, args)),
                ("transpose", [Ex { ty: Ty::Mat(c, r), .. }]) => Self::call(Ty::Mat(*r, *c), name, args),
                ("inverse", [Ex { ty: ty @ Ty::Mat(c, r), .. }]) if c == r => Self::call(ty.clone(), name, args.clone()),
                ("determinant", [Ex { ty: Ty::Mat(c, r), .. }]) if c == r => Self::call(FLOAT, name, args),
                ("matrixCompMult", [a, b]) if a.ty == b.ty && matches!(a.ty, Ty::Mat(..)) => {
                    let (a, b) = (a.clone(), b.clone());
                    self.per_column(a, Some(b), pos, |x, y| {
                        let ty = x.ty.clone();
                        Self::binary_ex(ty.clone(), "*", x, y.unwrap_or_else(|| Ex::zero(&ty)))
                    })?
                }
                ("outerProduct", [c, r]) if parts.iter().all(|p| p.0 != Bool && p.1 > 1) => {
                    let c = self.reuse(Self::cast(c.clone(), Float, parts[0].1));
                    let r = self.reuse(Self::cast(r.clone(), Float, parts[1].1));
                    let cols = (0..parts[1].1).map(|i| Self::binary_ex(c.ty.clone(), "*", c.clone(), Self::component(&r, i)));
                    Self::make(Ty::Mat(parts[1].1, parts[0].1), cols.collect())
                }
                ("bitCount" | "bitfieldReverse" | "findLSB" | "findMSB", [a]) if parts[0].0 == Int || parts[0].0 == Uint => {
                    let s = if name == "bitfieldReverse" { parts[0].0 } else { Int };
                    Self::call(vec(s), name, vec![a.clone()])
                }
                ("bitfieldExtract", [a, o, b]) if parts[0].0 == Int || parts[0].0 == Uint => {
                    Self::call(a.ty.clone(), name, vec![a.clone(), Self::cast(o.clone(), Int, 1), Self::cast(b.clone(), Int, 1)])
                }
                ("bitfieldInsert", [a, i, o, b]) if a.ty == i.ty && (parts[0].0 == Int || parts[0].0 == Uint) => {
                    let args = vec![a.clone(), i.clone(), Self::cast(o.clone(), Int, 1), Self::cast(b.clone(), Int, 1)];
                    Self::call(a.ty.clone(), name, args)
                }
                _ => return wrong(&args),
            },
        })
    }

    /// `mix(a, b, 条件)`：逐分量选。
    fn mix_bool(&mut self, args: Vec<Ex>, pos: Pos) -> Res<Ex> {
        let [a, b, c]: [Ex; 3] = args.try_into().unwrap_or_else(|_| unreachable!("调用的地方看过是三个"));
        let ty = if a.ty == b.ty { a.ty.clone() } else { self.common(&a.ty, &b.ty, pos)? };
        let Some((s, n)) = ty.parts().filter(|p| c.ty.parts().is_some_and(|c| c.1 == p.1)) else {
            return fail(pos, "mix 的参数不对");
        };
        let (a, b) = (self.coerce(a, &ty, pos)?, self.coerce(b, &ty, pos)?);
        let [a, b, c] = [a, b, c].map(|e| if n == 1 { e } else { self.reuse(e) });
        let pick = |i: u8| {
            let [a, b, c] = [&a, &b, &c].map(|e| Self::component(e, i));
            Ex { ty: Ty::Scalar(s), kind: ExKind::Select(c.into(), b.into(), a.into()) }
        };
        let mut v: Vec<Ex> = (0..n).map(pick).collect();
        Ok(if n == 1 { v.remove(0) } else { Self::make(ty, v) })
    }

    /// `fract(sin(dot(v, vec2(a, b))) * 大数)` 换成整数哈希：Vulkan 的 sin 精度不够，会出条纹（CompatibilityTransformer）。
    fn sine_hash(&mut self, e: &Ex) -> Option<Ex> {
        let ExKind::Binary("*", l, scale) = &e.kind else { return None };
        let ExKind::Builtin("sin", s) = &l.kind else { return None };
        let ExKind::Builtin("dot", d) = &s.first()?.kind else { return None };
        let v = d.first()?;
        let ok = e.ty == FLOAT && v.ty == Ty::Vec(Scalar::Float, 2) && d.get(1)?.value().is_some() && scale.value()?[0].f() > 100.0;
        ok.then(|| {
            self.m.hash = true;
            Ex { ty: FLOAT, kind: ExKind::Builtin("iris_hash21", vec![v.clone()]) }
        })
    }

    // ───────────────────────── 语句 ─────────────────────────

    fn stmts(&mut self, list: &[Stmt]) -> Res<()> {
        for s in list {
            self.stmt(s)?;
            // 后面的到不了，naga 也不许有
            let done = |c: &Vec<St>| matches!(c.last(), Some(St::Return(_) | St::Discard | St::Break | St::Continue));
            if self.ctx.code.last().is_some_and(done) {
                break;
            }
        }
        Ok(())
    }

    fn inner(&mut self, s: &Stmt) -> Res<Vec<St>> {
        Ok(self.capture(|l| l.scoped(|l| l.stmts(std::slice::from_ref(s))))?.1)
    }

    fn stmt(&mut self, s: &Stmt) -> Res<()> {
        self.nested(s.pos, |l| l.stmt_inner(s))
    }

    fn stmt_inner(&mut self, s: &Stmt) -> Res<()> {
        match &s.kind {
            StmtKind::Empty => {}
            StmtKind::Expr(e) => self.effect(e)?,
            StmtKind::Block(b) => self.scoped(|l| l.stmts(b))?,
            StmtKind::Decl(is_const, vars) => {
                for v in vars {
                    let (ty, init) = self.typed_init(v)?;
                    let id = match init {
                        Some(e) if *is_const && e.value().is_some() => self.constant(&v.name, e),
                        init => {
                            if matches!(ty, Ty::Void | Ty::Sampler(_) | Ty::Image(..)) {
                                return fail(v.pos, format!("不能声明 {} 的变量", ty.glsl()));
                            }
                            let id = self.new_var(&v.name, ty, true);
                            self.emit(St::Decl(id, init));
                            id
                        }
                    };
                    if let Some(s) = self.ctx.scopes.last_mut() {
                        s.insert(v.name.clone(), Binding::Var(id));
                    }
                }
            }
            StmtKind::If(c, yes, no) => {
                let c = self.boolean(c)?;
                let yes = self.inner(yes)?;
                let no = match no {
                    Some(n) => self.inner(n)?,
                    None => vec![],
                };
                match c.value() {
                    // 条件是常量的只留一边：包里很多 `if (选项)`
                    Some(v) => (if v[0] == C::B(true) { yes } else { no }).into_iter().for_each(|s| self.emit(s)),
                    None => self.emit(St::If(c, yes, no)),
                }
            }
            StmtKind::While(c, body) => self.looped(Some(c), None, body)?,
            StmtKind::For(init, c, step, body) => self.scoped(|l| {
                if let Some(i) = init {
                    l.stmt(i)?;
                }
                l.looped(c.as_ref(), step.as_ref(), body)
            })?,
            StmtKind::DoWhile(body, c) => {
                let body = self.inner(body)?;
                let (c, code) = self.capture(|l| l.boolean(c))?;
                if code.is_empty() {
                    self.emit(St::DoWhile(body, c));
                } else {
                    let mut check = code;
                    check.push(St::If(c, vec![], vec![St::Break]));
                    self.emit_checked(check, vec![], body);
                }
            }
            StmtKind::Switch(v, cases) => self.switch(v, cases)?,
            StmtKind::Break => self.emit(St::Break),
            StmtKind::Continue => self.emit(St::Continue),
            StmtKind::Discard => {
                if self.setup.stage != Stage::Fragment {
                    return fail(s.pos, "discard 只能用在片元着色器里");
                }
                self.ctx.impure = true;
                self.emit(St::Discard);
            }
            StmtKind::Return(e) => {
                let ret = self.ctx.ret.clone();
                let e = match e {
                    Some(e) => {
                        let v = self.ex(e)?;
                        if ret == Ty::Void { None } else { Some(self.coerce(v, &ret, e.pos)?) }
                    }
                    None if ret == Ty::Void => None,
                    None => return fail(s.pos, "return 要带返回值"),
                };
                self.emit(St::Return(e));
            }
        }
        Ok(())
    }

    /// `check`、`step` 从第二遍起在内容前面做（`continue` 也会走到），`before` 每遍都做。
    fn emit_checked(&mut self, step: Vec<St>, before: Vec<St>, body: Vec<St>) {
        let again = self.new_var("again", super::types::BOOL, true);
        let bool_ = |b: bool| Ex::constant(super::types::BOOL, [C::B(b)]);
        self.emit(St::Decl(again, Some(bool_(false))));
        let again = self.var(again);
        let mut all = vec![St::If(again.clone(), step, vec![]), St::Assign(again, bool_(true))];
        all.extend(before);
        all.extend(body);
        self.emit(St::For(None, None, all));
    }

    fn looped(&mut self, c: Option<&Expr>, step: Option<&Expr>, body: &Stmt) -> Res<()> {
        let (c, check) = match c {
            Some(c) => {
                let (c, code) = self.capture(|l| l.boolean(c))?;
                (Some(c), code)
            }
            None => (None, vec![]),
        };
        let body = self.inner(body)?;
        let mut step = match step {
            Some(s) => self.capture(|l| l.effect(s))?.1,
            None => vec![],
        };
        let short = step.is_empty() || (step.len() == 1 && matches!(step[0], St::Assign(..)));
        if check.is_empty() && short {
            self.emit(St::For(c, step.pop().map(Box::new), body));
            return Ok(());
        }
        let mut before = check;
        if let Some(c) = c {
            before.push(St::If(c, vec![], vec![St::Break]));
        }
        self.emit_checked(step, before, body);
        Ok(())
    }

    fn switch(&mut self, v: &Expr, cases: &[(Vec<Option<Expr>>, Vec<Stmt>)]) -> Res<()> {
        let pos = v.pos;
        let v = self.ex(v)?;
        if v.ty != INT && v.ty != UINT {
            return fail(pos, "switch 要用整数");
        }
        let mut out = Vec::new();
        self.scoped(|l| {
            for (labels, body) in cases {
                let mut values = Vec::new();
                for label in labels {
                    values.push(match label {
                        Some(e) => {
                            let v = l.ex(e)?;
                            match v.value().map(|v| v[0]) {
                                Some(c @ (C::I(_) | C::U(_))) => Some(c.int()),
                                _ => return fail(e.pos, "case 要写整数常量"),
                            }
                        }
                        None => None,
                    });
                }
                out.push((values, l.capture(|l| l.stmts(body))?.1));
            }
            Ok(())
        })?;
        // 一段里声明、别的段里用的变量：声明提到外面
        let mut hoist = Vec::new();
        for (_, body) in &mut out {
            for s in body.iter_mut() {
                if let St::Decl(v, init) = s {
                    hoist.push(St::Decl(*v, None));
                    let to = self.var(*v);
                    *s = match init.take() {
                        Some(i) => St::Assign(to, i),
                        None => St::If(Ex::constant(super::types::BOOL, [C::B(false)]), vec![], vec![]),
                    };
                }
            }
            body.retain(|s| !matches!(s, St::If(c, a, b) if c.value().is_some() && a.is_empty() && b.is_empty()));
        }
        hoist.into_iter().for_each(|s| self.emit(s));
        self.emit(St::Switch(v, out));
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Class {
    /// 逐分量、都是 float，参数个数从几到几
    Float(usize, usize),
    /// 逐分量，整数也行
    Any(usize),
    /// 向量算出一个 float
    Reduce(usize),
    Compare,
    Bools,
    Bits(Scalar, Scalar),
    Pack(&'static str, &'static str),
    Special,
}

const FUNCTIONS: &[(&str, Class)] = &[
    ("radians", Class::Float(1, 1)),
    ("degrees", Class::Float(1, 1)),
    ("sin", Class::Float(1, 1)),
    ("cos", Class::Float(1, 1)),
    ("tan", Class::Float(1, 1)),
    ("asin", Class::Float(1, 1)),
    ("acos", Class::Float(1, 1)),
    ("atan", Class::Float(1, 2)),
    ("sinh", Class::Float(1, 1)),
    ("cosh", Class::Float(1, 1)),
    ("tanh", Class::Float(1, 1)),
    ("asinh", Class::Float(1, 1)),
    ("acosh", Class::Float(1, 1)),
    ("atanh", Class::Float(1, 1)),
    ("pow", Class::Float(2, 2)),
    ("exp", Class::Float(1, 1)),
    ("log", Class::Float(1, 1)),
    ("exp2", Class::Float(1, 1)),
    ("log2", Class::Float(1, 1)),
    ("sqrt", Class::Float(1, 1)),
    ("inversesqrt", Class::Float(1, 1)),
    ("floor", Class::Float(1, 1)),
    ("trunc", Class::Float(1, 1)),
    ("round", Class::Float(1, 1)),
    ("roundEven", Class::Float(1, 1)),
    ("ceil", Class::Float(1, 1)),
    ("fract", Class::Float(1, 1)),
    ("mod", Class::Float(2, 2)),
    ("step", Class::Float(2, 2)),
    ("smoothstep", Class::Float(3, 3)),
    ("normalize", Class::Float(1, 1)),
    ("reflect", Class::Float(2, 2)),
    ("faceforward", Class::Float(3, 3)),
    ("dFdx", Class::Float(1, 1)),
    ("dFdy", Class::Float(1, 1)),
    ("fwidth", Class::Float(1, 1)),
    ("dFdxFine", Class::Float(1, 1)),
    ("dFdyFine", Class::Float(1, 1)),
    ("fwidthFine", Class::Float(1, 1)),
    ("dFdxCoarse", Class::Float(1, 1)),
    ("dFdyCoarse", Class::Float(1, 1)),
    ("fwidthCoarse", Class::Float(1, 1)),
    ("abs", Class::Any(1)),
    ("sign", Class::Any(1)),
    ("min", Class::Any(2)),
    ("max", Class::Any(2)),
    ("clamp", Class::Any(3)),
    ("mix", Class::Any(3)),
    ("length", Class::Reduce(1)),
    ("distance", Class::Reduce(2)),
    ("dot", Class::Reduce(2)),
    ("lessThan", Class::Compare),
    ("lessThanEqual", Class::Compare),
    ("greaterThan", Class::Compare),
    ("greaterThanEqual", Class::Compare),
    ("equal", Class::Compare),
    ("notEqual", Class::Compare),
    ("any", Class::Bools),
    ("all", Class::Bools),
    ("not", Class::Bools),
    ("floatBitsToInt", Class::Bits(Scalar::Float, Scalar::Int)),
    ("floatBitsToUint", Class::Bits(Scalar::Float, Scalar::Uint)),
    ("intBitsToFloat", Class::Bits(Scalar::Int, Scalar::Float)),
    ("uintBitsToFloat", Class::Bits(Scalar::Uint, Scalar::Float)),
    ("packUnorm2x16", Class::Pack("vec2", "uint")),
    ("packSnorm2x16", Class::Pack("vec2", "uint")),
    ("packHalf2x16", Class::Pack("vec2", "uint")),
    ("packUnorm4x8", Class::Pack("vec4", "uint")),
    ("packSnorm4x8", Class::Pack("vec4", "uint")),
    ("unpackUnorm2x16", Class::Pack("uint", "vec2")),
    ("unpackSnorm2x16", Class::Pack("uint", "vec2")),
    ("unpackHalf2x16", Class::Pack("uint", "vec2")),
    ("unpackUnorm4x8", Class::Pack("uint", "vec4")),
    ("unpackSnorm4x8", Class::Pack("uint", "vec4")),
    ("isnan", Class::Special),
    ("isinf", Class::Special),
    ("fma", Class::Special),
    ("ldexp", Class::Special),
    ("refract", Class::Special),
    ("cross", Class::Special),
    ("transpose", Class::Special),
    ("inverse", Class::Special),
    ("determinant", Class::Special),
    ("matrixCompMult", Class::Special),
    ("outerProduct", Class::Special),
    ("bitCount", Class::Special),
    ("bitfieldReverse", Class::Special),
    ("bitfieldExtract", Class::Special),
    ("bitfieldInsert", Class::Special),
    ("findLSB", Class::Special),
    ("findMSB", Class::Special),
];

/// GLSL 里有、这里没做的，报不支持而不是没有。
const MISSING: &[&str] = &[
    "frexp", "uaddCarry", "usubBorrow", "umulExtended", "imulExtended", "packDouble2x32", "unpackDouble2x32", "interpolateAtCentroid",
    "interpolateAtSample", "interpolateAtOffset", "noise1", "noise2", "noise3", "noise4", "barrier", "memoryBarrier", "atomicAdd",
];

fn is_builtin_function(n: &str) -> bool {
    FUNCTIONS.iter().any(|f| f.0 == n) || MISSING.contains(&n) || ["texture", "texelFetch", "shadow", "image"].iter().any(|p| n.starts_with(p))
}

/// 会缓存的内置量。
const NAMES: &[&str] = &[
    "gl_Vertex", "gl_Normal", "gl_Color", "gl_MultiTexCoord0", "gl_MultiTexCoord1", "gl_MultiTexCoord2", "gl_MultiTexCoord3",
    "gl_ModelViewMatrix", "gl_ProjectionMatrix", "gl_ModelViewProjectionMatrix", "gl_ModelViewMatrixInverse", "gl_ProjectionMatrixInverse",
    "gl_NormalMatrix", "gl_Position", "gl_FragCoord", "gl_FragDepth", "gl_Fog", "gl_PointSize", "gl_VertexID", "gl_InstanceID",
    "gl_FrontFacing", "gl_BackColor", "gl_FrontSecondaryColor", "gl_BackSecondaryColor", "gl_ClipVertex", "dhMaterialId",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::include::{Line, Text};

    /// 在和 `translate` 一样大的栈里跑：测试线程默认只有 2 MB。
    fn run(source: &str, stage: Stage) -> Res<Module> {
        std::thread::scope(|s| {
            let t = std::thread::Builder::new().stack_size(crate::translate::STACK).spawn_scoped(s, || run_here(source, stage));
            t.unwrap().join().unwrap()
        })
    }

    fn run_here(source: &str, stage: Stage) -> Res<Module> {
        let lines = source.lines().enumerate().map(|(i, l)| Line { text: l.into(), file: "a".into(), line: i as u32 + 1 }).collect();
        let (overridden, custom) = (BTreeSet::new(), BTreeMap::new());
        let setup = Setup { stage, family: Family::Geometry, shadow: false, overridden: &overridden, custom: &custom, buffers: &BTreeSet::new(), images: &BTreeMap::new() };
        lower(&parse(&Text { lines })?, &setup)
    }

    /// 1 万层的调用链、初值链、结构体链报错，不爆栈。
    #[test]
    fn long_chains_are_errors() {
        const N: usize = 10_000;
        let chain = |first: &str, step: &dyn Fn(usize) -> String, main: &str| {
            format!("{first}\n{}void main() {{ gl_FragColor = vec4({main}); }}", (1..N).map(step).collect::<String>())
        };
        let last = N - 1;
        let cases = [
            chain("float f0(float x) { return x; }", &|i| format!("float f{i}(float x) {{ return f{}(x) + 1.0; }}\n", i - 1), &format!("f{last}(1.0)")),
            chain("uniform float viewWidth;\nfloat g0 = viewWidth;", &|i| format!("float g{i} = g{} + 1.0;\n", i - 1), &format!("g{last}")),
            chain("struct S0 { float x; };", &|i| format!("struct S{i} {{ S{} a; }};\n", i - 1), &format!("S{last}[1](S{last}(1)).length()")),
        ];
        for c in cases {
            let e = run(&c, Stage::Fragment).err().map(|e| e.message);
            assert_eq!(e.as_deref(), Some("函数调用、初值或结构体套得太深"));
        }
    }

    /// 每层函数里再套很深的表达式、语句：总层数也有上限。
    #[test]
    fn deep_expressions_inside_long_chains_are_errors() {
        let sum = " + 1.0".repeat(1900);
        let f = |body: &dyn Fn(usize) -> String| (1..250).map(|i| format!("float f{i}(float x) {{ {} }}\n", body(i - 1))).collect::<String>();
        let (open, close) = ("{ ".repeat(200), "} ".repeat(200));
        for chain in [f(&|i| format!("return f{i}(x){sum};")), f(&|i| format!("float r = 0.0; {open} r = f{i}(x); {close} return r;"))] {
            let s = format!("float f0(float x) {{ return x; }}\n{chain}void main() {{ gl_FragColor = vec4(f249(1.0)); }}");
            let e = run(&s, Stage::Fragment).err().map(|e| e.message);
            assert_eq!(e.as_deref(), Some("语句和表达式套得太深"));
        }
    }

    /// 200 层是正常的。
    #[test]
    fn moderate_chains_are_fine() {
        let f: String = (1..200).map(|i| format!("float f{i}(float x) {{ return f{}(x) + 1.0; }}\n", i - 1)).collect();
        let s = format!("float f0(float x) {{ return x; }}\n{f}void main() {{ gl_FragColor = vec4(f199(1.0)); }}");
        assert_eq!(run(&s, Stage::Fragment).map(|m| m.funcs.len()).map_err(|e| e.message), Ok(201));
    }

    /// 包里自己写了 transpose 时，内置量里的 transpose 还是内置的。
    #[test]
    fn builtin_snippets_ignore_pack_functions() {
        let s = "mat4 transpose(mat4 m) { return m; }\nvoid main() { gl_Position = gl_ModelViewMatrixTranspose * gl_Vertex; }";
        let m = run(s, Stage::Vertex).map_err(|e| e.message).unwrap();
        assert_eq!(m.funcs.len(), 1, "只有 main");
    }

    /// 核心模式的名字声明不声明都一样，顶点色都乘上 ColorModulator；写错的名字照样报错。
    #[test]
    fn core_names_work_undeclared() {
        let body = "void main() { gl_Position = projectionMatrix * modelViewMatrix * vec4(vaPosition + vaNormal, 1.0) * vaColor; }";
        let decls = "uniform mat4 projectionMatrix, modelViewMatrix;\nin vec3 vaPosition, vaNormal;\nin vec4 vaColor;\n";
        for s in [body.to_string(), format!("{decls}{body}")] {
            let m = run(&s, Stage::Vertex).map_err(|e| e.message).unwrap();
            let inputs: Vec<&str> = m.inputs.iter().map(|i| VERTEX_INPUTS[*i].0).collect();
            assert_eq!(inputs, ["iris_Position", "iris_Color", "iris_Normal"]);
            assert_eq!(m.transform.iter().collect::<Vec<_>>(), ["ColorModulator", "ModelViewMat", "ProjMat"]);
        }
        let e = run("void main() { gl_Position = projMatrix * vec4(1.0); }", Stage::Vertex).err().map(|e| e.message);
        assert_eq!(e.as_deref(), Some("没有声明 projMatrix"));
    }
}
