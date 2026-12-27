//! 类型、常量和带类型的中间表示。

use super::parse::Name;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Scalar {
    Bool,
    Int,
    Uint,
    Float,
}

use Scalar::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SamplerTy {
    pub dim: u32,
    pub array: bool,
    pub shadow: bool,
    pub kind: Scalar,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Void,
    Scalar(Scalar),
    Vec(Scalar, u8),
    /// 列数、行数
    Mat(u8, u8),
    Array(Arc<Ty>, u32),
    Struct(Arc<StructTy>),
    Sampler(SamplerTy),
    /// `image3D`、`iimage2D`、`uimage1D` 一类：哪种数、几维
    Image(Scalar, u8),
}

#[derive(Debug)]
pub struct StructTy {
    /// 输出里的名字，不会重复
    pub name: String,
    pub fields: Vec<(Name, Ty)>,
}

// 结构体按名字算相等：输出里的名字不会重复
impl PartialEq for StructTy {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name
    }
}
impl Eq for StructTy {}
impl std::hash::Hash for StructTy {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.name.hash(h);
    }
}

pub const BOOL: Ty = Ty::Scalar(Bool);
pub const INT: Ty = Ty::Scalar(Int);
pub const UINT: Ty = Ty::Scalar(Uint);
pub const FLOAT: Ty = Ty::Scalar(Float);

impl Ty {
    pub fn vec(s: Scalar, n: u8) -> Ty {
        if n == 1 { Ty::Scalar(s) } else { Ty::Vec(s, n) }
    }

    /// 标量或向量的分量类型和个数。
    pub fn parts(&self) -> Option<(Scalar, u8)> {
        match self {
            Ty::Scalar(s) => Some((*s, 1)),
            Ty::Vec(s, n) => Some((*s, *n)),
            _ => None,
        }
    }

    pub fn is_scalar(&self) -> bool {
        matches!(self, Ty::Scalar(_))
    }

    /// 摊平后有几个分量；太大的（超过 100 万）给 `None`。
    pub fn count(&self) -> Option<u32> {
        match self {
            Ty::Void | Ty::Sampler(_) | Ty::Image(..) => Some(0),
            Ty::Scalar(_) => Some(1),
            Ty::Vec(_, n) => Some(*n as u32),
            Ty::Mat(c, r) => Some(*c as u32 * *r as u32),
            Ty::Array(t, n) => t.count()?.checked_mul(*n),
            Ty::Struct(s) => s.fields.iter().try_fold(0u32, |a, f| a.checked_add(f.1.count()?)),
        }
        .filter(|n| *n <= 1 << 20)
    }

    /// 取一个下标得到的类型。
    pub fn element(&self) -> Option<Ty> {
        match self {
            Ty::Vec(s, _) => Some(Ty::Scalar(*s)),
            Ty::Mat(_, r) => Some(Ty::Vec(Float, *r)),
            Ty::Array(t, _) => Some((**t).clone()),
            _ => None,
        }
    }

    pub fn len(&self) -> u32 {
        match self {
            Ty::Vec(_, n) | Ty::Mat(n, _) => *n as u32,
            Ty::Array(_, n) => *n,
            _ => 1,
        }
    }

    /// GLSL 的写法。数组的数组见 `print`。
    pub fn glsl(&self) -> String {
        match self {
            Ty::Void => "void".into(),
            Ty::Scalar(s) => ["bool", "int", "uint", "float"][*s as usize].into(),
            Ty::Vec(s, n) => format!("{}vec{n}", ["b", "i", "u", ""][*s as usize]),
            Ty::Mat(c, r) if c == r => format!("mat{c}"),
            Ty::Mat(c, r) => format!("mat{c}x{r}"),
            Ty::Array(t, n) => format!("{}[{n}]", t.glsl()),
            Ty::Struct(s) => s.name.clone(),
            Ty::Image(s, dim) => format!("{}image{dim}D", ["", "i", "u", ""][*s as usize]),
            Ty::Sampler(s) => {
                let dim = match s.dim {
                    6 => "Cube".into(),
                    d => format!("{d}D"),
                };
                let (a, b) = (if s.array { "Array" } else { "" }, if s.shadow { "Shadow" } else { "" });
                format!("{}sampler{dim}{a}{b}", ["", "i", "u", ""][s.kind as usize])
            }
        }
    }

    /// 内置类型的名字 → 类型。`double` 之类不支持的给 `None`。
    pub fn builtin(n: &str) -> Option<Ty> {
        let digit = |s: &str| s.parse::<u8>().ok().filter(|n| (2..=4).contains(n));
        Some(match n {
            "void" => Ty::Void,
            "bool" => BOOL,
            "int" => INT,
            "uint" => UINT,
            "float" => FLOAT,
            _ => {
                if let Some(s) = n.strip_prefix("mat") {
                    let (a, b) = s.split_once('x').unwrap_or((s, s));
                    return Some(Ty::Mat(digit(a)?, digit(b)?));
                }
                for (p, s) in [("vec", Float), ("ivec", Int), ("uvec", Uint), ("bvec", Bool)] {
                    if let Some(d) = n.strip_prefix(p) {
                        return Some(Ty::Vec(s, digit(d)?));
                    }
                }
                let (kind, s) = match n.as_bytes()[0] {
                    b'i' => (Int, &n[1..]),
                    b'u' => (Uint, &n[1..]),
                    _ => (Float, n),
                };
                let s = s.strip_prefix("sampler")?;
                let (s, shadow) = s.strip_suffix("Shadow").map_or((s, false), |s| (s, true));
                let (s, array) = s.strip_suffix("Array").map_or((s, false), |s| (s, true));
                let dim = match s {
                    "1D" => 1,
                    // 矩形贴图的坐标是像素，读的时候另外处理
                    "2D" => 2,
                    "3D" => 3,
                    "Cube" => 6,
                    _ => return None,
                };
                Ty::Sampler(SamplerTy { dim, array, shadow, kind })
            }
        })
    }
}

/// 常量的一个分量。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum C {
    B(bool),
    I(i32),
    U(u32),
    F(f32),
}

impl C {
    pub fn zero(s: Scalar) -> C {
        match s {
            Bool => C::B(false),
            Int => C::I(0),
            Uint => C::U(0),
            Float => C::F(0.0),
        }
    }

    pub fn f(self) -> f32 {
        match self {
            C::B(b) => b as u8 as f32,
            C::I(v) => v as f32,
            C::U(v) => v as f32,
            C::F(v) => v,
        }
    }

    pub fn int(self) -> i64 {
        match self {
            C::B(b) => b as i64,
            C::I(v) => v as i64,
            C::U(v) => v as i64,
            C::F(v) => v as i64,
        }
    }

    pub fn to(self, s: Scalar) -> C {
        match (s, self) {
            (Bool, C::F(v)) => C::B(v != 0.0),
            (Bool, v) => C::B(v.int() != 0),
            (Int, C::F(v)) => C::I(v as i32),
            (Int, v) => C::I(v.int() as i32),
            // 负数转 uint 在 GLSL 里没有定义，照常见驱动先转成 int
            (Uint, C::F(v)) => C::U(if v < 0.0 { v as i32 as u32 } else { v as u32 }),
            (Uint, v) => C::U(v.int() as u32),
            (Float, v) => C::F(v.f()),
        }
    }
}

/// 全局量和局部量的编号。
pub type VarId = u32;

/// 有类型、没有副作用的表达式。有副作用的已经拆成前面的语句。
#[derive(Clone, Debug)]
pub struct Ex {
    pub ty: Ty,
    pub kind: ExKind,
}

#[derive(Clone, Debug)]
pub enum ExKind {
    /// 按 `Ty` 摊平的分量
    Const(Arc<[C]>),
    Var(VarId),
    /// 采样器，编号在 `Module::samplers` 里
    Sampler(u32),
    /// 图像，编号在 `Module::images` 里
    Image(u32),
    Index(Box<Ex>, Box<Ex>),
    Field(Box<Ex>, usize),
    /// 只用在向量上，结果是标量或向量
    Swizzle(Box<Ex>, Vec<u8>),
    Unary(&'static str, Box<Ex>),
    Binary(&'static str, Box<Ex>, Box<Ex>),
    Select(Box<Ex>, Box<Ex>, Box<Ex>),
    /// 构造和转换
    Make(Vec<Ex>),
    /// 内置函数，名字是 naga 认得的
    Builtin(&'static str, Vec<Ex>),
    /// 自己的函数
    Call(u32, Vec<Ex>),
    /// 读贴图：函数名、采样器、其余参数
    Texture(&'static str, u32, Vec<Ex>),
    /// 取四个：编号在 `Module::gathers` 里
    Gather(u32, Vec<Ex>),
}

#[derive(Clone, Debug)]
pub enum St {
    Decl(VarId, Option<Ex>),
    Assign(Ex, Ex),
    Expr(Ex),
    If(Ex, Vec<St>, Vec<St>),
    /// 条件、每次之后做的一句、内容
    For(Option<Ex>, Option<Box<St>>, Vec<St>),
    DoWhile(Vec<St>, Ex),
    Switch(Ex, Vec<(Vec<Option<i64>>, Vec<St>)>),
    Break,
    Continue,
    Return(Option<Ex>),
    Discard,
}

impl Ex {
    pub fn constant(ty: Ty, v: impl Into<Arc<[C]>>) -> Ex {
        Ex { ty, kind: ExKind::Const(v.into()) }
    }

    pub fn float(v: f32) -> Ex {
        Ex::constant(FLOAT, [C::F(v)])
    }

    pub fn int(v: i32) -> Ex {
        Ex::constant(INT, [C::I(v)])
    }

    pub fn value(&self) -> Option<&Arc<[C]>> {
        match &self.kind {
            ExKind::Const(v) => Some(v),
            _ => None,
        }
    }

    /// 类型的零值。
    pub fn zero(ty: &Ty) -> Ex {
        fn add(t: &Ty, v: &mut Vec<C>) {
            match t {
                Ty::Scalar(s) => v.push(C::zero(*s)),
                Ty::Vec(s, n) => v.extend(std::iter::repeat_n(C::zero(*s), *n as usize)),
                Ty::Mat(c, r) => v.extend(std::iter::repeat_n(C::F(0.0), (c * r) as usize)),
                Ty::Array(t, n) => (0..*n).for_each(|_| add(t, v)),
                Ty::Struct(s) => s.fields.iter().for_each(|f| add(&f.1, v)),
                Ty::Void | Ty::Sampler(_) | Ty::Image(..) => {}
            }
        }
        let mut v = Vec::new();
        add(ty, &mut v);
        Ex::constant(ty.clone(), v)
    }

    /// 重复写几遍不会多算的。
    pub fn is_simple(&self) -> bool {
        match &self.kind {
            ExKind::Const(_) | ExKind::Var(_) => true,
            ExKind::Field(e, _) | ExKind::Swizzle(e, _) => e.is_simple(),
            ExKind::Index(a, i) => a.is_simple() && i.value().is_some(),
            _ => false,
        }
    }
}

/// `xyzw`、`rgba`、`stpq` → 分量下标。
pub fn swizzle(s: &str) -> Option<Vec<u8>> {
    if s.is_empty() || s.len() > 4 {
        return None;
    }
    ["xyzw", "rgba", "stpq"].iter().find_map(|set| s.chars().map(|c| set.find(c).map(|i| i as u8)).collect())
}
