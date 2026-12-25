//! 自定义 uniform 的表达式。
//! 照 Iris 82c5f0ad kroppeb/stareval/** 和 net/irisshaders/iris/parsing/IrisFunctions.java、uniforms/custom/CustomUniforms.java。
//! 改动：同一种写法对得上几个重载时取浮点的那个（Iris 报错）；没有 bvec；互相引用的只去掉环上的，不让整个包出错。

use crate::shader_props::CustomDef;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueType {
    Bool,
    Int,
    Float,
    Vec2,
    Vec3,
    Vec4,
    IVec2,
    IVec3,
    IVec4,
    Mat4,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i32),
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    IVec2([i32; 2]),
    IVec3([i32; 3]),
    IVec4([i32; 4]),
    /// 按列：`m[列][行]`
    Mat4([[f32; 4]; 4]),
}

use ValueType as T;

const FLOATS: [T; 4] = [T::Float, T::Vec2, T::Vec3, T::Vec4];
const INTS: [T; 4] = [T::Int, T::IVec2, T::IVec3, T::IVec4];

impl ValueType {
    /// GLSL 类型名；`mat3` 等表达式里用不到的给 `None`。
    pub fn from_glsl(name: &str) -> Option<ValueType> {
        Some(match name {
            "bool" => T::Bool,
            "int" => T::Int,
            "float" => T::Float,
            "vec2" => T::Vec2,
            "vec3" => T::Vec3,
            "vec4" => T::Vec4,
            "ivec2" => T::IVec2,
            "ivec3" => T::IVec3,
            "ivec4" => T::IVec4,
            "mat4" => T::Mat4,
            _ => return None,
        })
    }

    fn zero(self) -> Value {
        match self {
            T::Bool => Value::Bool(false),
            T::Mat4 => Value::Mat4([[0.0; 4]; 4]),
            t if t.is_int() => Value::ints(&vec![0; t.len()]),
            t => Value::floats(&vec![0.0; t.len()]),
        }
    }

    fn is_int(self) -> bool {
        INTS.contains(&self)
    }

    fn is_float(self) -> bool {
        FLOATS.contains(&self)
    }

    /// 分量数。
    fn len(self) -> usize {
        match self {
            T::Vec2 | T::IVec2 => 2,
            T::Vec3 | T::IVec3 => 3,
            T::Vec4 | T::IVec4 => 4,
            T::Mat4 => 16,
            _ => 1,
        }
    }
}

impl Value {
    pub fn ty(&self) -> ValueType {
        match self {
            Value::Bool(_) => T::Bool,
            Value::Int(_) => T::Int,
            Value::Float(_) => T::Float,
            Value::Vec2(_) => T::Vec2,
            Value::Vec3(_) => T::Vec3,
            Value::Vec4(_) => T::Vec4,
            Value::IVec2(_) => T::IVec2,
            Value::IVec3(_) => T::IVec3,
            Value::IVec4(_) => T::IVec4,
            Value::Mat4(_) => T::Mat4,
        }
    }

    fn floats(v: &[f32]) -> Value {
        match *v {
            [a, b] => Value::Vec2([a, b]),
            [a, b, c] => Value::Vec3([a, b, c]),
            [a, b, c, d] => Value::Vec4([a, b, c, d]),
            _ => Value::Float(v[0]),
        }
    }

    fn ints(v: &[i32]) -> Value {
        match *v {
            [a, b] => Value::IVec2([a, b]),
            [a, b, c] => Value::IVec3([a, b, c]),
            [a, b, c, d] => Value::IVec4([a, b, c, d]),
            _ => Value::Int(v[0]),
        }
    }

    fn as_floats(&self) -> &[f32] {
        match self {
            Value::Float(v) => std::slice::from_ref(v),
            Value::Vec2(v) => v,
            Value::Vec3(v) => v,
            Value::Vec4(v) => v,
            _ => &[0.0; 4],
        }
    }

    fn as_ints(&self) -> &[i32] {
        match self {
            Value::Int(v) => std::slice::from_ref(v),
            Value::IVec2(v) => v,
            Value::IVec3(v) => v,
            Value::IVec4(v) => v,
            _ => &[0; 4],
        }
    }

    fn f(&self) -> f32 {
        self.as_floats()[0]
    }

    fn i(&self) -> i32 {
        self.as_ints()[0]
    }

    fn b(&self) -> bool {
        *self == Value::Bool(true)
    }
}

// ---------------------------------------------------------------- 解析

enum Node {
    Number(Value),
    Id(String),
    /// 运算符、函数、分量访问（`<access$x>`）
    Call(String, Vec<usize>),
}

struct Parser<'a> {
    rest: &'a str,
    nodes: Vec<Node>,
    depth: u32,
}

type Res<X> = Result<X, String>;

const BINARY: &[(&str, &str, u32)] = &[
    ("==", "equals", 2),
    ("!=", "notEquals", 2),
    ("<=", "lessThanOrEquals", 2),
    (">=", "moreThanOrEquals", 2),
    ("&&", "and", 3),
    ("||", "or", 3),
    ("≠", "notEquals", 2),
    ("≤", "lessThanOrEquals", 2),
    ("≥", "moreThanOrEquals", 2),
    ("<", "lessThan", 2),
    (">", "moreThan", 2),
    ("*", "multiply", 0),
    ("/", "divide", 0),
    ("%", "remainder", 0),
    ("+", "add", 1),
    ("-", "subtract", 1),
];

impl Parser<'_> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start();
    }

    fn lit(&mut self, s: &str) -> bool {
        self.space();
        match self.rest.strip_prefix(s) {
            Some(r) => {
                self.rest = r;
                true
            }
            None => false,
        }
    }

    fn take(&mut self, f: impl Fn(char) -> bool) -> String {
        let n = self.rest.find(|c| !f(c)).unwrap_or(self.rest.len());
        let (a, b) = self.rest.split_at(n);
        self.rest = b;
        a.to_string()
    }

    fn add(&mut self, n: Node) -> usize {
        self.nodes.push(n);
        self.nodes.len() - 1
    }

    fn here(&self) -> String {
        match self.rest.chars().next() {
            Some(c) => format!("「{c}」"),
            None => "结尾".into(),
        }
    }

    /// 只收优先级数字小于 `max` 的运算符，同级左结合。
    fn expr(&mut self, max: u32) -> Res<usize> {
        let mut l = self.unary()?;
        loop {
            self.space();
            let Some((s, name, p)) = BINARY.iter().find(|b| self.rest.starts_with(b.0)) else { return Ok(l) };
            if *p >= max {
                return Ok(l);
            }
            self.rest = &self.rest[s.len()..];
            let r = self.expr(*p)?;
            l = self.add(Node::Call(name.to_string(), vec![l, r]));
        }
    }

    fn unary(&mut self) -> Res<usize> {
        self.depth += 1;
        if self.depth > 200 {
            return Err("嵌套太深".into());
        }
        let name = if self.lit("!") {
            "not"
        } else if self.lit("-") {
            "negate"
        } else {
            let v = self.atom();
            self.depth -= 1;
            return v;
        };
        let v = self.unary()?;
        self.depth -= 1;
        Ok(self.add(Node::Call(name.into(), vec![v])))
    }

    fn args(&mut self) -> Res<Vec<usize>> {
        let mut out = Vec::new();
        while !self.lit(")") {
            out.push(self.expr(9)?);
            if !self.lit(",") && !self.rest.starts_with(')') {
                return Err(format!("这里要逗号或右括号，却是{}", self.here()));
            }
        }
        Ok(out)
    }

    fn atom(&mut self) -> Res<usize> {
        self.space();
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let mut v = match self.rest.chars().next() {
            Some('(') => {
                self.rest = &self.rest[1..];
                let v = self.expr(9)?;
                if !self.lit(")") {
                    return Err(format!("括号没有合上，遇到{}", self.here()));
                }
                v
            }
            Some(c) if c.is_ascii_digit() || c == '.' => {
                let s = self.take(|c| word(c) || c == '.');
                let n = number(&s).ok_or_else(|| format!("认不出的数 {s}"))?;
                return Ok(self.add(Node::Number(n)));
            }
            Some(c) if word(c) => {
                let s = self.take(word);
                if self.lit("(") {
                    let a = self.args()?;
                    self.add(Node::Call(s, a))
                } else {
                    self.add(Node::Id(s))
                }
            }
            _ => return Err(format!("这里要一个值，却是{}", self.here())),
        };
        while self.rest.starts_with('.') {
            self.rest = &self.rest[1..];
            let a = self.take(word);
            if a.is_empty() {
                return Err("点后面要有分量名".into());
            }
            v = self.add(Node::Call(format!("<access${a}>"), vec![v]));
        }
        Ok(v)
    }
}

fn number(s: &str) -> Option<Value> {
    let int = match s.as_bytes() {
        [b'0', b'b', ..] => i32::from_str_radix(&s[2..], 2).ok(),
        [b'0', b'x', ..] => i32::from_str_radix(&s[2..], 16).ok(),
        [b'0', _, ..] => i32::from_str_radix(&s[1..], 8).ok(),
        _ => s.parse().ok(),
    };
    int.map(Value::Int).or_else(|| s.trim_end_matches(['f', 'F', 'd', 'D']).parse().ok().map(Value::Float))
}

// ---------------------------------------------------------------- 定类型

#[derive(Debug)]
enum Typed {
    Const(Value),
    Var(String, T),
    /// 整数到浮点
    Cast(Arc<Typed>),
    Call(String, Vec<Arc<Typed>>, T),
    /// 目标、变大时的时间、变小时的时间；编号指向 [`Smooth`]
    Smooth(usize, Arc<Typed>, Arc<Typed>, Arc<Typed>),
}

/// 认得的函数名，写错名字和参数对不上报不同的错。
const NAMES: &[&str] = &[
    "negate", "add", "subtract", "multiply", "divide", "remainder", "equals", "notEquals", "lessThanOrEquals", "moreThanOrEquals",
    "lessThan", "moreThan", "and", "or", "not", "torad", "todeg", "radians", "degrees", "sin", "cos", "tan", "asin", "acos", "atan", "atan2",
    "pow", "exp", "log", "exp2", "log2", "sqrt", "log10", "exp10", "abs", "sign", "signum", "floor", "ceil", "frac", "min", "max", "clamp",
    "mix", "edge", "fmod", "randomInt", "random", "if", "smooth", "between", "in", "vec2", "vec3", "vec4", "ivec2", "ivec3", "ivec4",
];

fn component(name: &str) -> Option<usize> {
    ["0rxs", "1gyt", "2bzp", "3awq"].iter().position(|s| name.len() == 1 && s.contains(name))
}

/// 返回类型是 `ret`、参数有 `n` 个的重载。
fn overloads(name: &str, ret: T, n: usize) -> Vec<Vec<T>> {
    let (float, int) = (ret.is_float(), ret.is_int());
    let same = |ok: bool| if ok { vec![vec![ret; n]] } else { vec![] };
    if let Some(a) = name.strip_prefix("<access$").and_then(|a| a.strip_suffix('>')) {
        let (Some(k), 1) = (component(a), n) else { return vec![] };
        return match ret {
            T::Vec4 => vec![vec![T::Mat4]],
            T::Float => FLOATS[1..].iter().filter(|t| t.len() > k).map(|t| vec![*t]).collect(),
            T::Int => INTS[1..].iter().filter(|t| t.len() > k).map(|t| vec![*t]).collect(),
            _ => vec![],
        };
    }
    match (name, n) {
        ("negate" | "abs", 1) | ("add" | "subtract" | "multiply", 2) | ("clamp", 3) => same(float || int),
        ("min" | "max", 2) => same(float || int),
        ("min" | "max", 3..=16) => same(ret == T::Float || int),
        ("divide", 2) => same(float),
        ("remainder" | "fmod" | "edge", 2) => same(ret == T::Float || int),
        ("equals" | "notEquals", 2) if ret == T::Bool => vec![vec![T::Bool; 2], vec![T::Int; 2], vec![T::Float; 2]],
        ("equals", 3) if ret == T::Bool => vec![vec![T::Float; 3]],
        ("lessThan" | "moreThan" | "lessThanOrEquals" | "moreThanOrEquals", 2) if ret == T::Bool => vec![vec![T::Int; 2], vec![T::Float; 2]],
        ("and" | "or", 2) | ("not", 1) => same(ret == T::Bool),
        ("between", 3) if ret == T::Bool => vec![vec![T::Int; 3], vec![T::Float; 3]],
        ("in", 2..=32) if ret == T::Bool => vec![vec![T::Float; n]],
        ("floor" | "ceil", 1) if ret == T::Int => vec![vec![T::Float]],
        ("floor" | "ceil", 1) => same(float),
        (
            "torad" | "todeg" | "radians" | "degrees" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "log" | "exp2" | "log2" | "sqrt"
            | "log10" | "exp10" | "sign" | "signum" | "frac",
            1,
        )
        | ("atan" | "atan2" | "pow" | "log", 2)
        | ("mix", 3)
        | ("random", 0 | 2)
        | ("smooth", 1..=4) => same(ret == T::Float),
        ("randomInt", 0..=2) => same(ret == T::Int),
        ("if", 3..=33) if n % 2 == 1 && (n == 3 || ret.len() == 1) && ret != T::Mat4 => {
            vec![(0..n).map(|i| if i % 2 == 0 && i + 1 < n { T::Bool } else { ret }).collect()]
        }
        ("vec2" | "vec3" | "vec4", _) if T::from_glsl(name) == Some(ret) && n == ret.len() => vec![vec![T::Float; n]],
        ("ivec2" | "ivec3" | "ivec4", _) if T::from_glsl(name) == Some(ret) && n == ret.len() => vec![vec![T::Int; n]],
        _ => vec![],
    }
}

struct Resolver<'a> {
    nodes: &'a [Node],
    types: &'a dyn Fn(&str) -> Option<T>,
    /// 同一个节点按同样的要求只算一次，否则嵌套深了是指数时间
    memo: HashMap<(usize, T, bool, bool), Option<Arc<Typed>>>,
    smooth: &'a mut usize,
}

impl Resolver<'_> {
    /// ExpressionResolver.resolveExpressionInternal。`direct`、`implicit`：准不准不带、带隐式转换。
    fn get(&mut self, ty: T, node: usize, direct: bool, implicit: bool) -> Res<Option<Arc<Typed>>> {
        let key = (node, ty, direct, implicit);
        if let Some(r) = self.memo.get(&key) {
            return Ok(r.clone());
        }
        let nodes = self.nodes;
        let (e, have) = match &nodes[node] {
            Node::Call(name, args) => {
                let r = self.call(ty, name, args, direct, implicit)?;
                self.memo.insert(key, r.clone());
                return Ok(r);
            }
            Node::Number(v) => (Typed::Const(*v), v.ty()),
            // Iris 没有这两个字，OptiFine 的文档里有
            Node::Id(name) if name == "true" || name == "false" => (Typed::Const(Value::Bool(name == "true")), T::Bool),
            Node::Id(name) => {
                let t = (self.types)(name).ok_or_else(|| format!("不认识的名字 {name}"))?;
                (Typed::Var(name.clone(), t), t)
            }
        };
        let r = if have == ty {
            Some(Arc::new(e))
        } else if implicit && have == T::Int && ty == T::Float {
            Some(Arc::new(Typed::Cast(Arc::new(e))))
        } else {
            None
        };
        self.memo.insert(key, r.clone());
        Ok(r)
    }

    fn call(&mut self, ty: T, name: &str, args: &[usize], direct: bool, implicit: bool) -> Res<Option<Arc<Typed>>> {
        if direct && let Some(r) = self.overload(ty, name, args, false)? {
            return Ok(Some(r));
        }
        if !implicit {
            return Ok(None);
        }
        if ty == T::Float && let Some(r) = self.call(T::Int, name, args, true, true)? {
            return Ok(Some(Arc::new(Typed::Cast(r))));
        }
        self.overload(ty, name, args, true)
    }

    fn overload(&mut self, ty: T, name: &str, args: &[usize], implicit: bool) -> Res<Option<Arc<Typed>>> {
        if !NAMES.contains(&name) && !name.starts_with('<') {
            return Err(format!("没有函数 {name}"));
        }
        let mut found = None;
        for params in overloads(name, ty, args.len()) {
            let mut out = Vec::new();
            for (a, p) in args.iter().zip(&params) {
                match self.get(*p, *a, !implicit || args.len() > 1, implicit)? {
                    Some(e) => out.push(e),
                    None => break,
                }
            }
            if out.len() == args.len() {
                found = Some(out);
            }
        }
        let Some(mut a) = found else { return Ok(None) };
        if name != "smooth" {
            return Ok(Some(Arc::new(Typed::Call(name.into(), a, ty))));
        }
        // 开头是写死的数时当编号，不用（为了和 OptiFine 兼容）；只有一个参数时是目标
        if a.len() > 1 && matches!(self.nodes[args[0]], Node::Number(_)) {
            a.remove(0);
        }
        let one = Arc::new(Typed::Const(Value::Float(1.0)));
        let up = a.get(1).unwrap_or(&one).clone();
        let down = a.get(2).unwrap_or(&up).clone();
        *self.smooth += 1;
        Ok(Some(Arc::new(Typed::Smooth(*self.smooth - 1, a[0].clone(), up, down))))
    }
}

fn variables(e: &Typed, out: &mut Vec<String>) {
    match e {
        Typed::Const(_) => {}
        Typed::Var(n, _) => out.push(n.clone()),
        Typed::Cast(e) => variables(e, out),
        Typed::Call(_, a, _) => a.iter().for_each(|e| variables(e, out)),
        Typed::Smooth(_, a, b, c) => [a, b, c].iter().for_each(|e| variables(e, out)),
    }
}

// ---------------------------------------------------------------- 求值

/// SmoothFloat.java。
#[derive(Clone, Default)]
struct Smooth {
    value: Option<f32>,
}

impl Smooth {
    fn update(&mut self, target: f32, up: f32, down: f32, dt: f32) -> f32 {
        let v = match self.value {
            None => target,
            Some(old) => {
                let time = if target > old { up } else { down };
                if time == 0.0 {
                    target
                } else {
                    // 照 Iris：时间乘 0.1 当半衰期
                    let k = 1.0 / (time * 0.1 / std::f32::consts::LN_2);
                    let a = 1.0 - (-k * dt).exp();
                    (1.0 - a) * old + a * target
                }
            }
        };
        self.value = Some(v);
        v
    }
}

struct Run<'a> {
    input: &'a dyn Fn(&str) -> Option<Value>,
    done: &'a BTreeMap<String, Value>,
    smooth: &'a mut [Smooth],
    random: &'a mut u64,
    dt: f32,
}

impl Run<'_> {
    fn next_random(&mut self) -> u32 {
        // xorshift64*
        *self.random ^= *self.random >> 12;
        *self.random ^= *self.random << 25;
        *self.random ^= *self.random >> 27;
        (self.random.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) as u32
    }

    fn eval(&mut self, e: &Typed) -> Value {
        match e {
            Typed::Const(v) => *v,
            Typed::Var(n, t) => match self.done.get(n).copied().or_else(|| (self.input)(n)) {
                Some(v) if v.ty() == *t => v,
                // 引擎给的类型和表里不同：标量互相转，其余当 0
                Some(Value::Int(i)) if *t == T::Float => Value::Float(i as f32),
                Some(Value::Float(f)) if *t == T::Int => Value::Int(f as i32),
                Some(Value::Bool(b)) if *t == T::Int => Value::Int(b as i32),
                Some(Value::Int(i)) if *t == T::Bool => Value::Bool(i != 0),
                _ => t.zero(),
            },
            Typed::Cast(e) => Value::Float(self.eval(e).i() as f32),
            Typed::Smooth(i, target, up, down) => {
                let [t, u, d] = [target, up, down].map(|e| self.eval(e).f());
                Value::Float(self.smooth[*i].update(t, u, d, self.dt))
            }
            Typed::Call(name, args, ret) => {
                if name == "if" {
                    let mut i = 0;
                    while i + 1 < args.len() {
                        if self.eval(&args[i]).b() {
                            return self.eval(&args[i + 1]);
                        }
                        i += 2;
                    }
                    return self.eval(&args[i]);
                }
                let v: Vec<Value> = args.iter().map(|e| self.eval(e)).collect();
                self.apply(name, &v, *ret)
            }
        }
    }

    fn apply(&mut self, name: &str, v: &[Value], ret: T) -> Value {
        if let Some(k) = name.strip_prefix("<access$").and_then(|a| component(a.trim_end_matches('>'))) {
            return match v[0] {
                Value::Mat4(m) => Value::Vec4(m[k]),
                x if x.ty().is_int() => Value::Int(x.as_ints()[k]),
                x => Value::Float(x.as_floats()[k]),
            };
        }
        if ret == T::Bool {
            let float = v[0].ty() == T::Float;
            let cmp = |i: fn(&i32, &i32) -> bool, f: fn(&f32, &f32) -> bool| if float { f(&v[0].f(), &v[1].f()) } else { i(&v[0].i(), &v[1].i()) };
            return Value::Bool(match name {
                "not" => !v[0].b(),
                "and" => v[0].b() && v[1].b(),
                "or" => v[0].b() || v[1].b(),
                "equals" if v.len() == 3 => (v[0].f() - v[1].f()).abs() <= v[2].f(),
                "equals" => v[0] == v[1],
                "notEquals" => v[0] != v[1],
                "lessThan" => cmp(i32::lt, f32::lt),
                "moreThan" => cmp(i32::gt, f32::gt),
                "lessThanOrEquals" => cmp(i32::le, f32::le),
                "moreThanOrEquals" => cmp(i32::ge, f32::ge),
                "between" if float => v[0].f() >= v[1].f() && v[0].f() <= v[2].f(),
                "between" => v[0].i() >= v[1].i() && v[0].i() <= v[2].i(),
                // "in"
                _ => v[1..].iter().any(|x| x.f() == v[0].f()),
            });
        }
        if name.trim_start_matches('i').starts_with("vec") {
            return if ret.is_int() { Value::ints(&v.iter().map(Value::i).collect::<Vec<_>>()) } else { Value::floats(&v.iter().map(Value::f).collect::<Vec<_>>()) };
        }
        match name {
            "random" => {
                let r = (self.next_random() >> 8) as f32 / (1 << 24) as f32;
                return Value::Float(if v.is_empty() { r } else { v[0].f() + r * (v[1].f() - v[0].f()) });
            }
            "randomInt" => {
                let r = self.next_random();
                let (lo, n) = match v {
                    [] => return Value::Int(r as i32),
                    [n] => (0, n.i()),
                    [a, b, ..] => (a.i(), b.i().wrapping_sub(a.i())),
                };
                return Value::Int(lo.wrapping_add((r % n.max(1) as u32) as i32));
            }
            _ => {}
        }
        if ret.is_int() {
            if v[0].ty() == T::Float {
                let f = v[0].f();
                return Value::Int(if name == "ceil" { f.ceil() } else { f.floor() } as i32);
            }
            let one = |c: usize| {
                let x = |i: usize| v[i].as_ints()[c];
                match name {
                    "negate" => x(0).wrapping_neg(),
                    "abs" => x(0).wrapping_abs(),
                    "add" => x(0).wrapping_add(x(1)),
                    "subtract" => x(0).wrapping_sub(x(1)),
                    "multiply" => x(0).wrapping_mul(x(1)),
                    "remainder" => x(0).checked_rem(x(1)).unwrap_or(0),
                    "fmod" => x(0).checked_rem_euclid(x(1)).map_or(0, |r| if r != 0 && x(1) < 0 { r + x(1) } else { r }),
                    "edge" => (x(1) >= x(0)) as i32,
                    "clamp" => x(0).min(x(2)).max(x(1)),
                    // 照 Iris：三个以上参数时只看头两个（IrisFunctions 的循环里写成了 params[1]）
                    "min" => x(0).min(x(1)),
                    _ => x(0).max(x(1)),
                }
            };
            return Value::ints(&(0..ret.len()).map(one).collect::<Vec<_>>());
        }
        let one = |c: usize| {
            let x = |i: usize| v[i].as_floats()[c];
            let d = |f: fn(f64) -> f64| f(x(0) as f64) as f32;
            match (name, v.len()) {
                ("negate", _) => -x(0),
                ("abs", _) => x(0).abs(),
                ("add", _) => x(0) + x(1),
                ("subtract", _) => x(0) - x(1),
                ("multiply", _) => x(0) * x(1),
                ("divide", _) => x(0) / x(1),
                ("remainder", _) => x(0) % x(1),
                ("fmod", _) => (x(0) % x(1) + x(1)) % x(1),
                ("edge", _) => (x(1) >= x(0)) as u8 as f32,
                ("mix", _) => x(0) + (x(1) - x(0)) * x(2),
                ("clamp", _) => x(0).min(x(2)).max(x(1)),
                ("min", _) => x(0).min(x(1)),
                ("max", _) => x(0).max(x(1)),
                ("floor", _) => x(0).floor(),
                ("ceil", _) => x(0).ceil(),
                ("frac", _) => d(|a| a - a.floor()),
                ("sign" | "signum", _) => if x(0) == 0.0 { 0.0 } else { x(0).signum() },
                ("torad" | "radians", _) => d(f64::to_radians),
                ("todeg" | "degrees", _) => d(f64::to_degrees),
                ("sin", _) => d(f64::sin),
                ("cos", _) => d(f64::cos),
                ("tan", _) => d(f64::tan),
                ("asin", _) => d(f64::asin),
                ("acos", _) => d(f64::acos),
                ("atan", 1) => d(f64::atan),
                ("atan" | "atan2", _) => (x(0) as f64).atan2(x(1) as f64) as f32,
                ("pow", _) => (x(0) as f64).powf(x(1) as f64) as f32,
                ("exp", _) => d(f64::exp),
                ("exp2", _) => d(f64::exp2),
                ("exp10", _) => d(|a| 10f64.powf(a)),
                ("log", 1) => d(f64::ln),
                ("log", _) => ((x(1) as f64).ln() / (x(0) as f64).ln()) as f32,
                ("log2", _) => d(f64::log2),
                ("log10", _) => d(f64::log10),
                ("sqrt", _) => d(f64::sqrt),
                _ => 0.0,
            }
        };
        Value::floats(&(0..ret.len()).map(one).collect::<Vec<_>>())
    }
}

/// 编译好的全部自定义 uniform，按依赖先后。
#[derive(Default)]
pub struct CustomUniforms {
    order: Vec<(String, Arc<Typed>)>,
    smooth: Vec<Smooth>,
    values: BTreeMap<String, Value>,
    random: u64,
}

impl CustomUniforms {
    /// 编译。写错的去掉，每个一条警告。
    pub(crate) fn compile(defs: &[CustomDef], warnings: &mut Vec<String>) -> CustomUniforms {
        let mut out = CustomUniforms { random: 0x9e37_79b9_7f4a_7c15, ..Default::default() };
        let mut types: HashMap<&str, T> = HashMap::new();
        let mut list: Vec<(&CustomDef, T)> = Vec::new();
        for d in defs {
            let bad = match T::from_glsl(&d.ty).filter(|t| matches!(t, T::Bool | T::Int | T::Float | T::Vec2 | T::Vec3 | T::Vec4)) {
                None => format!("类型 {} 不能用", d.ty),
                Some(_) if standard(&d.name).is_some() && !crate::uniforms::replaceable(&d.name) => "和自带的 uniform 重名".into(),
                Some(_) if types.contains_key(d.name.as_str()) => "写了两遍，用先写的".into(),
                Some(t) => {
                    types.insert(&d.name, t);
                    list.push((d, t));
                    continue;
                }
            };
            warnings.push(format!("自定义 uniform {}：{bad}", d.name));
        }
        let lookup = |n: &str| types.get(n).copied().or_else(|| standard(n));
        let mut exprs: Vec<(String, Arc<Typed>, Vec<String>)> = Vec::new();
        let mut smooth = 0;
        for (d, t) in list {
            let mut p = Parser { rest: &d.expr, nodes: Vec::new(), depth: 0 };
            let r = p.expr(9).and_then(|root| {
                p.space();
                if !p.rest.is_empty() {
                    return Err(format!("多出来{}", p.here()));
                }
                let mut r = Resolver { nodes: &p.nodes, types: &lookup, memo: HashMap::new(), smooth: &mut smooth };
                r.get(t, root, true, true)?.ok_or_else(|| format!("算不出 {} 类型的值", d.ty))
            });
            match r {
                Ok(e) => {
                    let mut uses = Vec::new();
                    variables(&e, &mut uses);
                    uses.retain(|u| types.contains_key(u.as_str()));
                    exprs.push((d.name.clone(), e, uses));
                }
                Err(m) => warnings.push(format!("自定义 uniform {}：{m}（{}）", d.name, d.expr)),
            }
        }
        out.smooth = vec![Smooth::default(); smooth];
        // 依赖都排好了的才能排
        while !exprs.is_empty() {
            let (ready, rest): (Vec<_>, Vec<_>) = exprs.into_iter().partition(|e| e.2.iter().all(|u| out.order.iter().any(|o| o.0 == *u)));
            exprs = rest;
            if ready.is_empty() {
                warnings.extend(exprs.iter().map(|e| format!("自定义 uniform {}：用到的变量有问题，或者绕回了自己", e.0)));
                break;
            }
            out.order.extend(ready.into_iter().map(|e| (e.0, e.1)));
        }
        out
    }

    /// 求一帧。`input` 按名字给标准 uniform 的值，`frame_time` 是这一帧的秒数。
    /// 返回全部 `uniform.` 和 `variable.` 的值。
    pub fn eval(&mut self, input: &dyn Fn(&str) -> Option<Value>, frame_time: f32) -> &BTreeMap<String, Value> {
        self.values.clear();
        for (name, e) in &self.order {
            let v = Run { input, done: &self.values, smooth: &mut self.smooth, random: &mut self.random, dt: frame_time }.eval(e);
            self.values.insert(name.clone(), v);
        }
        &self.values
    }

    /// 上一次求值的结果。
    pub fn value(&self, name: &str) -> Option<Value> {
        self.values.get(name).copied()
    }

    /// 能求值的名字，按求值的先后。
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(|o| o.0.as_str())
    }
}

fn standard(name: &str) -> Option<T> {
    T::from_glsl(crate::uniforms::find(name)?.ty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ty: &str, expr: &str) -> std::result::Result<Value, String> {
        let d = CustomDef { ty: ty.into(), name: "v".into(), expr: expr.into(), is_uniform: true };
        let mut w = Vec::new();
        let mut c = CustomUniforms::compile(&[d], &mut w);
        let input = |n: &str| match n {
            "eyeBrightness" => Some(Value::IVec2([15, 240])),
            "worldTime" => Some(Value::Int(-7)),
            "skyColor" => Some(Value::Vec3([0.1, 0.2, 0.3])),
            "is_sneaking" => Some(Value::Bool(true)),
            _ => None,
        };
        c.eval(&input, 0.1).get("v").copied().ok_or(w.join("；"))
    }

    #[test]
    fn functions() {
        let f = |e: &str| match run("float", e) {
            Ok(Value::Float(v)) => v,
            x => panic!("{e} → {x:?}"),
        };
        for (e, want) in [
            ("10 / 4", 2.5),
            ("8 - 3 - 2", 3.0),
            ("2 * -3 + 1", -5.0),
            ("worldTime % 4", -3.0),
            ("fmod(worldTime, 4)", 1.0),
            ("fmod(-7.0, 4.0)", 1.0),
            ("eyeBrightness.y / 240.0", 1.0),
            ("skyColor.b", 0.3),
            ("log(2, 8)", 3.0),
            ("clamp(5, 0, 1.5)", 1.5),
            ("max(1, 2, 9)", 2.0),
            ("mix(1, 3, 0.25)", 1.5),
            ("edge(2, 1)", 0.0),
            ("0x10 + 010", 24.0),
            ("if(is_sneaking && worldTime < 0, 1, 0)", 1.0),
            ("if(equals(1.0, 1.05, 0.1), 7, 0)", 7.0),
            ("-signum(-0.5 * 2.0)", 1.0),
            ("(vec2(1, 2) * vec2(3, 4)).y", 8.0),
        ] {
            assert!((f(e) - want).abs() < 1e-5, "{e} = {}，应为 {want}", f(e));
        }
        assert_eq!(run("int", "floor(2.7) + 1"), Ok(Value::Int(3)));
        assert_eq!(run("bool", "between(3, 1, 3) || 1 ≥ 2"), Ok(Value::Bool(true)));
    }

    #[test]
    fn errors() {
        for (ty, e) in [("int", "1.5"), ("float", "nofun(1)"), ("float", "(1"), ("float", "1 2"), ("float", ""), ("vec2", "vec2(1)"), ("float", "skyColor.w"), ("mat4", "1")] {
            assert!(run(ty, e).is_err(), "{e}");
        }
        let deep = "(".repeat(100_000);
        assert!(run("float", &deep).unwrap_err().contains("太深"));
        // 嵌套不会变成指数时间
        let nest = (0..150).fold("1".to_string(), |s, _| format!("({s} + 1)"));
        assert_eq!(run("float", &nest), Ok(Value::Float(151.0)));
    }
}
