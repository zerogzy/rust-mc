//! 中间表示 → 规整的 Vulkan GLSL 450，和两个阶段之间的对接。

use super::lower::{ImageUse, Module, SamplerUse, Varying};
use super::parse::{Fail, Res};
use super::types::*;
use super::{PUSH, TRANSFORM, VERTEX_INPUTS};
use crate::{CompareFunc, Stage};
use crate::translate::{BlockLayout, FRAME_BINDING, FRAME_SET, SAMPLER_SET, TRANSFORM_BINDING};
use std::collections::BTreeSet;
use std::fmt::Write;

/// 阶段之间的一个位置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub ty: Ty,
    pub flat: bool,
    pub noperspective: bool,
    /// 顶点里读什么
    from: String,
    /// 片元里写到哪、写什么
    to: String,
}

/// 数组的数组摊平成一维：naga 的前端不认多维数组。给出最里面的元素和总个数。
fn flat(t: &Ty) -> (&Ty, u32) {
    match t {
        Ty::Array(e, n) => {
            let (t, m) = flat(e);
            (t, n * m)
        }
        t => (t, 1),
    }
}

/// 有数组成员的结构体。naga 给结构体里的数组按 std140 定步长，和外面的数组类型不同，整个赋值通不过校验，要逐个元素来。
fn holds_array(t: &Ty) -> bool {
    match t {
        Ty::Struct(s) => s.fields.iter().any(|f| matches!(f.1, Ty::Array(..)) || holds_array(&f.1)),
        Ty::Array(e, _) => holds_array(e),
        _ => false,
    }
}

/// 一个量拆成的标量或向量：路径、两边对照用的键、类型。
fn leaves(ty: &Ty, path: &str, key: &str, out: &mut Vec<(String, String, Scalar, u8)>) {
    match ty {
        Ty::Scalar(s) => out.push((path.into(), key.into(), *s, 1)),
        Ty::Vec(s, n) => out.push((path.into(), key.into(), *s, *n)),
        Ty::Mat(c, r) => (0..*c).for_each(|i| leaves(&Ty::Vec(Scalar::Float, *r), &format!("{path}[{i}]"), &format!("{key}[{i}]"), out)),
        Ty::Array(..) => {
            let (t, n) = flat(ty);
            (0..n).for_each(|i| leaves(t, &format!("{path}[{i}]"), &format!("{key}[{i}]"), out));
        }
        Ty::Struct(s) => s.fields.iter().enumerate().for_each(|(i, f)| leaves(&f.1, &format!("{path}.m{i}"), &format!("{key}.{}", f.0), out)),
        Ty::Void | Ty::Sampler(_) | Ty::Image(..) => {}
    }
}

/// 按名字（或写明的位置）对上后一个阶段读的和前一个写的。读了、没写的不在结果里，后一个那边保持 0。
/// 几何着色器读的每个顶点一份，多一层数组，`to` 里的下标是 `v`。
pub fn link(vertex: &Module, fragment: &Module) -> Res<Vec<Link>> {
    let written = if vertex.primitive.is_some() { &vertex.emits } else { &vertex.varyings };
    let arrayed = fragment.primitive.is_some();
    let mut inputs: Vec<&Varying> = fragment.varyings.iter().collect();
    inputs.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = Vec::new();
    for v in inputs {
        let named = written.iter().find(|w| w.name == v.name);
        let Some(w) = named.or_else(|| written.iter().find(|w| w.location.is_some() && w.location == v.location)) else { continue };
        let (a, b) = (&vertex.vars[w.var as usize], &fragment.vars[v.var as usize]);
        let (mut have, mut want) = (Vec::new(), Vec::new());
        leaves(&a.ty, &a.text, "", &mut have);
        match &b.ty {
            Ty::Array(e, _) if arrayed => {
                if matches!(**e, Ty::Array(..)) {
                    return Err(Fail { pos: None, message: format!("几何着色器读的 {} 是数组", v.name), unsupported: true });
                }
                leaves(e, &format!("{}[v]", b.text), "", &mut want);
            }
            t => leaves(t, &b.text, "", &mut want),
        }
        for (to, key, s, n) in want {
            let Some((from, _, from_s, from_n)) = have.iter().find(|h| h.1 == key) else { continue };
            // bool 不能传，按 uint
            let kind = if s == Scalar::Bool { Scalar::Uint } else { s };
            let size = n.min(*from_n);
            let ty = Ty::vec(kind, size);
            let part = if *from_n > size { &["", ".x", ".xy", ".xyz"][size as usize] } else { "" };
            let from = if *from_s == kind { format!("{from}{part}") } else { format!("{}({from}{part})", ty.glsl()) };
            let i = out.len();
            let mut value = if arrayed { format!("link{i}[v]") } else { format!("link{i}") };
            if n > size {
                let zero = if s == Scalar::Float { ", 0.0" } else { ", 0" };
                value = format!("{}({value}{})", Ty::vec(s, n).glsl(), zero.repeat((n - size) as usize));
            } else if s != kind {
                value = format!("{}({value})", Ty::vec(s, n).glsl());
            }
            out.push(Link {
                flat: v.flat || kind != Scalar::Float,
                noperspective: v.noperspective,
                ty,
                from,
                to: format!("{to} = {value};"),
            });
        }
    }
    if out.len() > 32 {
        return Err(Fail { pos: None, message: format!("阶段之间传的量要 {} 个位置，最多 32", out.len()), unsupported: false });
    }
    Ok(out)
}

/// 输出一个阶段要的其余信息。
pub struct Target<'a> {
    pub stage: Stage,
    /// 这个阶段读的（顶点着色器没有）
    pub from: &'a [Link],
    /// 这个阶段写的（片元着色器没有）
    pub to: &'a [Link],
    /// 给 shaderc 编：用真正的 textureGather。naga 的前端没有，先占位
    pub shaderc: bool,
    pub frame: &'a BlockLayout,
    /// 两个阶段合起来的采样器，绑定号是下标的两倍
    pub samplers: &'a [SamplerUse],
    /// 几个阶段合起来的图像和它们的格式，绑定号接在采样器后面
    pub images: &'a [(ImageUse, &'static str)],
    /// 几个阶段合起来的 SSBO 编号，绑定号接在图像后面
    pub buffers: &'a [u32],
    /// 阴影程序，正向深度
    pub shadow: bool,
    /// 留下的片元输出位置
    pub outputs: &'a BTreeSet<u32>,
    pub alpha_test: Option<CompareFunc>,
    /// 顶点着色器后面还有几何着色器
    pub raw: bool,
    /// 顶点着色器自己从地形的缓冲取数，不要顶点输入
    pub pull: Option<Pull>,
    /// 远景的片元着色器：不归这一级画的像素丢掉
    pub ring: bool,
}

/// 远景从顶点传给片元的位置和级别，放在哪个位置上。包自己传的从 0 开始排。
const RING: u32 = 31;

/// 取什么数、环境光遮蔽怎么给。
#[derive(Clone, Copy)]
pub struct Pull {
    /// 放在颜色的 alpha 里，不乘进颜色
    pub separate_ao: bool,
    pub ao_level: f32,
    /// 取的是远景的面
    pub distant: bool,
}

struct Printer<'a> {
    m: &'a Module,
    /// 类型声明，边用边加
    types: String,
    declared: BTreeSet<String>,
    out: String,
    indent: usize,
    temps: u32,
}

/// 数组元素的位置：根、下标里的常量部分、动态的部分。
struct Place {
    root: String,
    fixed: u32,
    moving: Vec<String>,
}

impl Place {
    fn at(&self, i: u32) -> String {
        let n = self.fixed + i;
        if self.moving.is_empty() {
            return format!("{}[{n}]", self.root);
        }
        let mut s = self.moving.join(" + ");
        if n > 0 {
            s = format!("{s} + {n}");
        }
        format!("{}[{s}]", self.root)
    }
}

/// f32 的写法。GLSL 写不出无穷大和 NaN，换成最大的数和 0。
fn number(v: f32) -> String {
    let v = if v.is_nan() { 0.0 } else { v.clamp(f32::MIN, f32::MAX) };
    if v.is_sign_negative() { format!("({v:?})") } else { format!("{v:?}") }
}

fn literal(c: C) -> String {
    match c {
        C::B(b) => b.to_string(),
        C::I(i32::MIN) => "(-2147483647 - 1)".into(),
        C::I(v) if v < 0 => format!("({v})"),
        C::I(v) => v.to_string(),
        C::U(v) => format!("{v}u"),
        C::F(v) => number(v),
    }
}

impl Printer<'_> {
    /// 类型的基本名和后缀：`float`、`[3]`。
    fn ty(&mut self, t: &Ty) -> (String, String) {
        match t {
            Ty::Array(..) => {
                let (e, n) = flat(t);
                (self.ty(e).0, if n == 0 { "[]".into() } else { format!("[{n}]") })
            }
            Ty::Struct(s) => {
                if self.declared.insert(s.name.clone()) {
                    let fields: Vec<(String, String)> = s.fields.iter().map(|f| self.ty(&f.1)).collect();
                    let _ = write!(self.types, "struct {} {{", s.name);
                    for (i, (a, b)) in fields.iter().enumerate() {
                        let _ = write!(self.types, " {a} m{i}{b};");
                    }
                    self.types.push_str(" };\n");
                    if s.fields.iter().any(|f| matches!(f.1, Ty::Array(..))) {
                        self.maker(s, &fields);
                    }
                }
                (s.name.clone(), String::new())
            }
            t => (t.glsl(), String::new()),
        }
    }

    /// 有数组成员的结构体不能直接构造，写一个函数逐个元素填。
    fn maker(&mut self, s: &StructTy, fields: &[(String, String)]) {
        let params: Vec<String> = fields.iter().enumerate().map(|(i, (a, b))| format!("{a} a{i}{b}")).collect();
        let _ = write!(self.types, "{0} make_{0}({1}) {{ {0} r;", s.name, params.join(", "));
        for (i, f) in s.fields.iter().enumerate() {
            match &f.1 {
                Ty::Array(..) => (0..flat(&f.1).1).for_each(|j| {
                    let _ = write!(self.types, " r.m{i}[{j}] = a{i}[{j}];");
                }),
                _ => {
                    let _ = write!(self.types, " r.m{i} = a{i};");
                }
            }
        }
        self.types.push_str(" return r; }\n");
    }

    fn whole(&mut self, t: &Ty) -> String {
        let (a, b) = self.ty(t);
        a + &b
    }

    fn constant(&mut self, t: &Ty, v: &[C]) -> String {
        match t {
            Ty::Scalar(_) => literal(v[0]),
            Ty::Vec(..) => {
                let same = v.windows(2).all(|w| w[0] == w[1]);
                let list: Vec<String> = v.iter().take(if same { 1 } else { 4 }).map(|c| literal(*c)).collect();
                format!("{}({})", t.glsl(), list.join(", "))
            }
            Ty::Array(..) => {
                let (e, _) = flat(t);
                let n = e.count().unwrap_or(1).max(1) as usize;
                let list: Vec<String> = v.chunks(n).map(|v| self.constant(e, v)).collect();
                self.composite(t, &list)
            }
            _ => {
                let parts: Vec<Ty> = match t {
                    Ty::Struct(s) => s.fields.iter().map(|f| f.1.clone()).collect(),
                    t => vec![t.element().unwrap_or(Ty::Void); t.len() as usize],
                };
                let mut at = 0;
                let mut list = Vec::new();
                for p in &parts {
                    let n = p.count().unwrap_or(0) as usize;
                    list.push(self.constant(p, &v[at..at + n]));
                    at += n;
                }
                self.composite(t, &list)
            }
        }
    }

    /// 由各部分的文字拼成数组（已经摊平的元素）、结构体、矩阵。
    fn composite(&mut self, t: &Ty, parts: &[String]) -> String {
        let name = self.whole(t);
        let make = matches!(t, Ty::Struct(s) if s.fields.iter().any(|f| matches!(f.1, Ty::Array(..))));
        format!("{}{name}({})", if make { "make_" } else { "" }, parts.join(", "))
    }

    /// 数组类型的表达式在哪：顺着下标找到根。
    fn place(&mut self, e: &Ex) -> Place {
        if let ExKind::Index(a, i) = &e.kind
            && matches!(a.ty, Ty::Array(..))
        {
            let mut p = self.place(a);
            let step = flat(&e.ty).1;
            match i.value() {
                Some(v) => p.fixed += v[0].int() as u32 * step,
                None => {
                    let mut s = self.ex(i);
                    if i.ty == UINT {
                        s = format!("int({s})");
                    }
                    p.moving.push(if step == 1 { s } else { format!("{s} * {step}") });
                }
            }
            return p;
        }
        let root = match &e.kind {
            ExKind::Field(a, i) => self.member(a, *i),
            _ => self.ex(e),
        };
        Place { root, fixed: 0, moving: Vec::new() }
    }

    /// 数组的每个元素（摊平的）。调用的地方保证不是函数调用。
    fn elements(&mut self, e: &Ex) -> Vec<String> {
        match &e.kind {
            ExKind::Const(v) => {
                let (t, _) = flat(&e.ty);
                let n = t.count().unwrap_or(1).max(1) as usize;
                v.chunks(n).map(|v| self.constant(t, v)).collect()
            }
            ExKind::Make(v) => v.iter().flat_map(|e| if matches!(e.ty, Ty::Array(..)) { self.elements(e) } else { vec![self.ex(e)] }).collect(),
            _ => {
                let p = self.place(e);
                (0..flat(&e.ty).1).map(|i| p.at(i)).collect()
            }
        }
    }

    /// 结构体的第 `i` 个成员。SSBO 的块没有实例名：带实例名时 naga 先把整个块读出来，里面有不定长数组就编不过。
    fn member(&mut self, a: &Ex, i: usize) -> String {
        let block = matches!(a.kind, ExKind::Var(v) if self.m.buffers.iter().any(|b| b.var == v));
        format!("{}{}m{i}", self.ex(a), if block { '_' } else { '.' })
    }

    fn list(&mut self, v: &[Ex]) -> String {
        v.iter().map(|e| self.ex(e)).collect::<Vec<_>>().join(", ")
    }

    fn ex(&mut self, e: &Ex) -> String {
        match &e.kind {
            ExKind::Const(v) => self.constant(&e.ty, v),
            ExKind::Var(v) => self.m.vars[*v as usize].text.clone(),
            ExKind::Sampler(_) => String::new(),
            ExKind::Image(i) => image(&self.m.images[*i as usize]),
            // 数组里的一行、结构体里的数组不能整个读，拼一个
            ExKind::Index(..) | ExKind::Field(..) if matches!(e.ty, Ty::Array(..)) => {
                let v = self.elements(e);
                self.composite(&e.ty, &v)
            }
            ExKind::Index(a, i) => match a.ty {
                Ty::Array(..) => self.place(e).at(0),
                _ => format!("{}[{}]", self.ex(a), self.ex(i)),
            },
            ExKind::Field(a, i) => self.member(a, *i),
            ExKind::Swizzle(a, p) => {
                let p: String = p.iter().map(|i| ['x', 'y', 'z', 'w'][*i as usize]).collect();
                format!("{}.{p}", self.ex(a))
            }
            ExKind::Unary(op, a) => format!("({op}{})", self.ex(a)),
            ExKind::Binary(op, a, b) => format!("({} {op} {})", self.ex(a), self.ex(b)),
            ExKind::Select(c, a, b) => format!("({} ? {} : {})", self.ex(c), self.ex(a), self.ex(b)),
            ExKind::Make(_) if matches!(e.ty, Ty::Array(..)) => {
                let v = self.elements(e);
                self.composite(&e.ty, &v)
            }
            ExKind::Make(v) => {
                let v: Vec<String> = v.iter().map(|e| self.ex(e)).collect();
                self.composite(&e.ty, &v)
            }
            ExKind::Builtin(n, v) => format!("{n}({})", self.list(v)),
            ExKind::Call(f, v) => format!("{}({})", self.m.funcs[*f as usize].name, self.list(v)),
            ExKind::Texture(n, s, v) => {
                let args = self.list(v);
                format!("{n}({}, {args})", self.sampler(*s))
            }
            ExKind::Gather(g, v) => format!("iris_gather{g}({})", self.list(v)),
        }
    }

    fn sampler(&self, i: u32) -> String {
        let s = &self.m.samplers[i as usize];
        let n = slot(s);
        format!("{}({n}_t, {n}_s)", s.ty_name())
    }

    fn line(&mut self, s: &str) {
        self.out.extend(std::iter::repeat_n("    ", self.indent));
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn block(&mut self, v: &[St]) {
        self.indent += 1;
        v.iter().for_each(|s| self.st(s));
        self.indent -= 1;
    }

    /// 简单的一句，不带分号。
    fn simple(&mut self, s: &St) -> String {
        match s {
            St::Assign(a, b) => format!("{} = {}", self.ex(a), self.ex(b)),
            St::Expr(e) => self.ex(e),
            _ => String::new(),
        }
    }

    fn st(&mut self, s: &St) {
        match s {
            St::Decl(v, init) => {
                let info = &self.m.vars[*v as usize];
                let (a, b) = self.ty(&info.ty);
                let init = init.as_ref().map(|e| format!(" = {}", self.ex(e))).unwrap_or_default();
                self.line(&format!("{a} {}{b}{init};", info.text));
            }
            St::Assign(to, v) if matches!(to.ty, Ty::Array(..)) && !matches!(to.kind, ExKind::Var(_)) => {
                let from = if matches!(v.kind, ExKind::Const(_) | ExKind::Var(_) | ExKind::Index(..) | ExKind::Field(..)) {
                    self.elements(v)
                } else {
                    self.temps += 1;
                    let (a, b) = self.ty(&v.ty);
                    let (value, name) = (self.ex(v), format!("tmp{}", self.temps));
                    self.line(&format!("{a} {name}{b} = {value};"));
                    (0..flat(&v.ty).1).map(|i| format!("{name}[{i}]")).collect()
                };
                let to = self.place(to);
                for (i, f) in from.iter().enumerate() {
                    self.line(&format!("{} = {f};", to.at(i as u32)));
                }
            }
            St::Assign(..) | St::Expr(_) => {
                let s = self.simple(s) + ";";
                self.line(&s);
            }
            St::If(c, yes, no) => {
                let c = self.ex(c);
                // 只有否则的：条件反过来
                if yes.is_empty() && !no.is_empty() {
                    self.line(&format!("if (!{c}) {{"));
                    self.block(no);
                } else {
                    self.line(&format!("if ({c}) {{"));
                    self.block(yes);
                    if !no.is_empty() {
                        self.line("} else {");
                        self.block(no);
                    }
                }
                self.line("}");
            }
            St::For(c, step, body) => {
                let c = c.as_ref().map(|c| self.ex(c)).unwrap_or_else(|| "true".into());
                match step {
                    Some(s) => {
                        let s = self.simple(s);
                        self.line(&format!("for (; {c}; {s}) {{"));
                    }
                    None => self.line(&format!("while ({c}) {{")),
                }
                self.block(body);
                self.line("}");
            }
            St::DoWhile(body, c) => {
                self.line("do {");
                self.block(body);
                let c = self.ex(c);
                self.line(&format!("}} while ({c});"));
            }
            St::Switch(v, cases) => {
                let uint = v.ty == UINT;
                let v = self.ex(v);
                self.line(&format!("switch ({v}) {{"));
                for (labels, body) in cases {
                    for l in labels {
                        match l {
                            Some(n) if uint => self.line(&format!("case {n}u:")),
                            Some(n) => self.line(&format!("case {}:", literal(C::I(*n as i32)))),
                            None => self.line("default:"),
                        }
                    }
                    self.block(body);
                }
                self.line("}");
            }
            St::Break => self.line("break;"),
            St::Continue => self.line("continue;"),
            St::Return(None) => self.line("return;"),
            St::Return(Some(e)) => {
                let e = self.ex(e);
                self.line(&format!("return {e};"));
            }
            St::Discard => self.line("discard;"),
        }
    }
}

/// 采样器在输出里的名字；同名不同类型的分开。
fn slot(s: &SamplerUse) -> String {
    let clean: String = s.name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("s_{}_{}", clean.trim_matches('_').replace("__", "_"), s.ty_name())
}

/// 图像在输出里的名字。
fn image(i: &ImageUse) -> String {
    format!("i_{}", i.name)
}

impl SamplerUse {
    fn ty_name(&self) -> String {
        Ty::Sampler(self.ty).glsl()
    }
}

/// std140 布局。成员只有标量、向量、矩阵。
pub fn std140<'a>(members: impl IntoIterator<Item = (&'a str, &'a str)>) -> BlockLayout {
    let mut out = BlockLayout::default();
    let mut at = 0u32;
    for (name, ty) in members {
        let (align, size) = match Ty::builtin(ty) {
            Some(Ty::Vec(_, 2)) => (8, 8),
            Some(Ty::Vec(_, 3)) => (16, 12),
            Some(Ty::Vec(..)) => (16, 16),
            // 每列占 16 字节
            Some(Ty::Mat(c, _)) => (16, c as u32 * 16),
            _ => (4, 4),
        };
        at = at.next_multiple_of(align);
        out.members.push(crate::translate::Member { name: name.into(), ty: ty.into(), count: None, offset: at, size });
        at += size;
    }
    out.size = at.next_multiple_of(16);
    out
}

fn uniform_block(out: &mut String, layout: &str, name: &str, members: impl IntoIterator<Item = (String, String)>) {
    let _ = writeln!(out, "layout({layout}) uniform {name}_block {{");
    for (n, ty) in members {
        let _ = writeln!(out, "    {} u_{n};", if ty == "bool" { "int" } else { &ty });
    }
    let _ = writeln!(out, "}} {name};");
}

pub fn print(m: &Module, t: &Target) -> String {
    let geometry = m.primitive.is_some();
    // 后面还有几何着色器的，位置到那里才换算
    let raw = t.stage == Stage::Vertex && t.raw;
    let mut p = Printer { m, types: String::new(), declared: BTreeSet::new(), out: String::new(), indent: 0, temps: 0 };

    // 全局变量和常量
    let mut privates: Vec<u32> = m.privates.clone();
    privates.sort_unstable();
    for v in privates {
        let info = &m.vars[v as usize];
        let (a, b) = p.ty(&info.ty);
        p.line(&format!("{a} {}{b};", info.text));
    }
    for v in &m.shared {
        let info = &m.vars[*v as usize];
        let (a, b) = p.ty(&info.ty);
        p.line(&format!("shared {a} {}{b};", info.text));
    }
    for (i, b) in m.buffers.iter().enumerate() {
        let info = &m.vars[b.var as usize];
        let Ty::Struct(s) = &info.ty else { continue };
        let at = t.samplers.len() * 2 + t.images.len() + t.buffers.iter().position(|n| *n == b.number).unwrap_or(0);
        let fields: String = s.fields.iter().enumerate().map(|(i, f)| (i, p.ty(&f.1))).map(|(i, (a, n))| format!(" {a} {}_m{i}{n};", info.text)).collect();
        p.line(&format!("layout(std430, set = {SAMPLER_SET}, binding = {at}) buffer iris_buffer{i} {{{fields} }};"));
    }
    if m.memory {
        // naga 的前端没有，内容在中间表示里换，见 translate
        p.line(&format!("void iris_memory() {{ {}(); }}", if t.shaderc { "memoryBarrier" } else { "barrier" }));
    }
    // 要用函数构造的不能是 const，进 main 时赋值
    let mut late = Vec::new();
    for v in &m.consts {
        let info = &m.vars[*v as usize];
        let (a, b) = p.ty(&info.ty);
        let value = info.constant.as_ref().map(|c| p.constant(&info.ty, c)).unwrap_or_default();
        if holds_array(&info.ty) {
            p.line(&format!("{a} {}{b};", info.text));
            late.push(format!("{} = {value};", info.text));
        } else {
            p.line(&format!("const {a} {}{b} = {value};", info.text));
        }
    }
    if m.hash {
        p.out.push_str(HASH);
    }
    for (i, g) in m.gathers.iter().enumerate() {
        // 内容在 naga 的中间表示里换成真正的 gather，见 translate
        let s = p.sampler(g.sampler);
        let (args, call) = if m.samplers[g.sampler as usize].ty.shadow { ("vec2 p, float r", "vec3(p, r)") } else { ("vec2 p", "p") };
        let args = if m.samplers[g.sampler as usize].ty.dim == 6 { args.replacen("vec2", "vec3", 1) } else { args.into() };
        if t.shaderc {
            let shadow = m.samplers[g.sampler as usize].ty.shadow;
            let (f, offset) = g.offset.map_or(("textureGather", String::new()), |[x, y]| ("textureGatherOffset", format!(", ivec2({x}, {y})")));
            let (r, c) = if shadow { (", r", String::new()) } else { ("", format!(", {}", g.component)) };
            let _ = writeln!(p.out, "vec4 iris_gather{i}({args}) {{ return {f}({s}, p{r}{offset}{c}); }}");
            continue;
        }
        let _ = writeln!(p.out, "vec4 iris_gather{i}({args}) {{ return vec4(textureLod({s}, {call}, 0.0)); }}");
    }
    if geometry {
        p.line("void iris_emit();");
    }
    for f in &m.funcs {
        let ret = p.whole(&f.ret);
        let params: Vec<String> = f
            .params
            .iter()
            .map(|(v, how)| {
                let info = &m.vars[*v as usize];
                let (a, b) = p.ty(&info.ty);
                format!("{how}{a} {}{b}", info.text)
            })
            .collect();
        p.line(&format!("{ret} {}({}) {{", f.name, params.join(", ")));
        p.block(&f.body);
        p.line("}");
    }

    // 生成的 main
    let text = |v: Option<u32>| v.map(|v| m.vars[v as usize].text.clone());
    // 包输出 OpenGL 的 -1～1；主画面换成反向深度，阴影换成正向的 0～1（DepthTransformer.transformPosition）
    let z = if t.shadow { "0.5 * (p.z + p.w)" } else { "0.5 * (p.w - p.z)" };
    if geometry {
        p.line("void iris_emit() {");
        p.indent = 1;
        p.line(&format!("vec4 p = {};", text(m.position).unwrap_or_else(|| "vec4(0.0)".into())));
        p.line(&format!("gl_Position = vec4(p.xy, {z}, p.w);"));
        for (i, l) in t.to.iter().enumerate() {
            p.line(&format!("next{i} = {};", l.from));
        }
        p.line("EmitVertex();");
        p.indent = 0;
        p.line("}");
    }
    p.line("void main() {");
    p.indent = 1;
    if let Some(shape) = &m.primitive {
        p.line(&format!("for (int v = 0; v < {}; v++) {{", shape.corners));
        p.indent = 2;
        if let Some(c) = text(m.corners) {
            p.line(&format!("{c}[v] = gl_in[v].gl_Position;"));
        }
        t.from.iter().for_each(|l| p.line(&l.to));
        p.indent = 1;
        p.line("}");
    }
    if t.ring {
        p.line("if (!rmc_mine(rmc_ring)) { discard; }");
    }
    if t.stage == Stage::Fragment {
        t.from.iter().for_each(|l| p.line(&l.to));
        if let Some(d) = text(m.depth) {
            // 没写到的分支里还是原来的深度
            p.line(&if t.shadow { format!("{d} = gl_FragCoord.z;") } else { format!("{d} = 1.0 - gl_FragCoord.z;") });
        }
    }
    late.iter().for_each(|s| p.line(s));
    if t.pull.is_some() {
        p.line(if t.pull.is_some_and(|p| p.distant) { "rmc_fetch_distant(iris_push.u_rmc_part);" } else { "rmc_fetch();" });
    }
    m.init.iter().for_each(|s| p.st(s));
    p.line(&format!("{}();", m.main));
    if geometry || t.stage == Stage::Compute {
    } else if t.stage == Stage::Vertex {
        let pos = text(m.position).unwrap_or_else(|| "vec4(0.0)".into());
        p.line(&format!("vec4 p = {pos};"));
        p.line(&if raw { "gl_Position = p;".into() } else { format!("gl_Position = vec4(p.xy, {z}, p.w);") });
        if t.pull.is_some() {
            if t.pull.is_some_and(|p| p.distant) && !t.shadow {
                // 两级重叠的那一条，粗的往后让一点，不然会闪
                p.line("gl_Position.z /= 1.0 + 0.001 * rmc_ring_out.w;");
            }
            p.line("if (rmc_skip) { gl_Position = vec4(0.0, 0.0, -1.0, 1.0); }");
        }
        for (i, l) in t.to.iter().enumerate() {
            p.line(&format!("link{i} = {};", l.from));
        }
    } else {
        if let (Some(f), Some(a)) = (t.alpha_test, text(m.alpha)) {
            let op = match f {
                CompareFunc::Never => "",
                CompareFunc::Less => "<",
                CompareFunc::Equal => "==",
                CompareFunc::LEqual => "<=",
                CompareFunc::Greater => ">",
                CompareFunc::NotEqual => "!=",
                CompareFunc::GEqual => ">=",
                CompareFunc::Always => "",
            };
            let pass = if op.is_empty() { "false".into() } else { format!("{a}.a {op} iris_push.u_iris_currentAlphaTest") };
            p.line(&format!("if (!({pass})) {{ discard; }}"));
        }
        for (at, v) in &m.outputs {
            if t.outputs.contains(at) {
                p.line(&format!("out{at} = {};", m.vars[*v as usize].text));
            }
        }
        if let Some(d) = text(m.depth) {
            p.line(&if t.shadow { format!("gl_FragDepth = {d};") } else { format!("gl_FragDepth = 1.0 - {d};") });
        }
    }
    p.indent = 0;
    p.line("}");

    // 声明在前面
    let mut head = String::from("#version 450 core\n");
    if t.stage == Stage::Vertex {
        head.push_str("invariant gl_Position;\n");
        for i in m.inputs.iter().filter(|_| t.pull.is_none()) {
            let (n, ty) = VERTEX_INPUTS[*i];
            let _ = writeln!(head, "layout(location = {i}) in {ty} in_{n};");
        }
    }
    if t.stage == Stage::Compute {
        let [x, y, z] = m.compute.local;
        let _ = writeln!(head, "layout(local_size_x = {x}, local_size_y = {y}, local_size_z = {z}) in;");
    }
    for (i, (u, format)) in t.images.iter().enumerate().filter(|(_, x)| m.images.contains(&x.0)) {
        let at = t.samplers.len() * 2 + i;
        let _ = writeln!(head, "layout({format}, set = {SAMPLER_SET}, binding = {at}) uniform {} {};", Ty::Image(u.kind, u.dim).glsl(), image(u));
    }
    if let Some(s) = &m.primitive {
        let _ = writeln!(head, "layout({}) in;\nlayout({}, max_vertices = {}) out;", s.from, s.to, s.max);
    }
    let sides = [(t.from, "in", "link", if geometry { "[]" } else { "" }), (t.to, "out", if geometry { "next" } else { "link" }, "")];
    for (list, dir, name, many) in sides {
        for (i, l) in list.iter().enumerate() {
            let q = if l.flat { "flat " } else if l.noperspective { "noperspective " } else { "" };
            let _ = writeln!(head, "layout(location = {i}) {q}{dir} {} {name}{i}{many};", l.ty.glsl());
        }
    }
    if t.stage == Stage::Fragment {
        for (at, v) in m.outputs.iter().filter(|o| t.outputs.contains(o.0)) {
            let _ = writeln!(head, "layout(location = {at}) out {} out{at};", m.vars[*v as usize].ty.glsl());
        }
    }
    if !m.frame.is_empty() {
        let members = t.frame.members.iter().map(|m| (m.name.clone(), m.ty.clone()));
        uniform_block(&mut head, &format!("std140, set = {FRAME_SET}, binding = {FRAME_BINDING}"), "iris_frame", members);
    }
    let fixed = |v: &[(&str, &str)]| v.iter().map(|m| (m.0.to_string(), m.1.to_string())).collect::<Vec<_>>();
    if !m.transform.is_empty() {
        uniform_block(&mut head, &format!("std140, set = {FRAME_SET}, binding = {TRANSFORM_BINDING}"), "iris_transform", fixed(TRANSFORM));
    }
    if !m.push.is_empty() || (t.alpha_test.is_some() && m.alpha.is_some()) || t.pull.is_some_and(|p| p.distant) {
        uniform_block(&mut head, "push_constant", "iris_push", fixed(PUSH));
    }
    for s in &m.samplers {
        let at = t.samplers.iter().position(|x| x == s).unwrap_or(0) * 2;
        let n = slot(s);
        let texture = Ty::Sampler(SamplerTy { shadow: false, ..s.ty }).glsl().replace("sampler", "texture");
        let sampler = if s.ty.shadow { "samplerShadow" } else { "sampler" };
        let _ = writeln!(head, "layout(set = {SAMPLER_SET}, binding = {at}) uniform {texture} {n}_t;");
        let _ = writeln!(head, "layout(set = {SAMPLER_SET}, binding = {}) uniform {sampler} {n}_s;", at + 1);
    }
    if let Some(pull) = t.pull {
        for (n, ty) in VERTEX_INPUTS {
            let _ = writeln!(head, "{ty} in_{n};");
        }
        let _ = writeln!(head, "const bool RMC_SEPARATE_AO = {};\nconst float RMC_AO_LEVEL = {:?};", pull.separate_ao, pull.ao_level);
        head.push_str(include_str!("frame.glsl"));
        head.push_str(include_str!("pull.glsl"));
        if pull.distant {
            let _ = writeln!(head, "layout(location = {RING}) out vec4 rmc_ring_out;");
            head.push_str(include_str!("distant.glsl"));
        }
    }
    if t.ring {
        let _ = writeln!(head, "layout(location = {RING}) in vec4 rmc_ring;");
        head.push_str(include_str!("frame.glsl"));
        head.push_str(include_str!("ring.glsl"));
    }
    head + &p.types + &p.out
}

/// CompatibilityTransformer 的 iris_hash21。
const HASH: &str = "float iris_hash21(vec2 p) {
    uvec2 q = floatBitsToUint(p);
    uint h = q.x * 3266489917u + q.y;
    h = h * 747796405u + 2891336453u;
    h = ((h >> 15u) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return float(h) * 2.3283064e-10;
}
";
