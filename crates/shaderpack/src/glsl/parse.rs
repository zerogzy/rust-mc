//! 预处理过的 GLSL → 语法树。只管语法，类型在 `lower` 里算。

use crate::include::Text;
use std::collections::HashSet;
use std::sync::Arc;

/// 嵌套深度上限（design.md D9）。
const MAX_NEST: u32 = 256;
/// 一个表达式的树最多多深：`a + a + …` 是一直往左长的。
const MAX_DEPTH: u32 = 2000;

pub type Name = Arc<str>;

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    Ident(Name),
    Int(i32),
    Uint(u32),
    Float(f32),
    /// 运算符和标点
    P(&'static str),
    End,
}

/// 出错的位置：`Text` 里的第几行。
pub type Pos = u32;

#[derive(Clone, Debug)]
pub struct Fail {
    pub pos: Option<Pos>,
    pub message: String,
    /// 不是写错，是这个版本不支持
    pub unsupported: bool,
}

pub type Res<T> = Result<T, Fail>;

pub fn fail<T>(pos: Pos, message: impl Into<String>) -> Res<T> {
    Err(Fail { pos: Some(pos), message: message.into(), unsupported: false })
}

const OPS: &[&str] = &[
    "<<=", ">>=", "++", "--", "<=", ">=", "==", "!=", "&&", "||", "^^", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "<<", ">>", "(", ")", "[",
    "]", "{", "}", ".", ",", ";", ":", "?", "=", "+", "-", "*", "/", "%", "<", ">", "!", "~", "&", "|", "^",
];

pub fn lex(text: &Text) -> Res<Vec<(Tok, Pos)>> {
    let mut out = Vec::new();
    for (i, line) in text.lines.iter().enumerate() {
        let pos = i as Pos;
        let mut rest = line.text.as_str();
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            let Some(c) = rest.chars().next() else { break };
            let digit_next = rest[c.len_utf8()..].starts_with(|c: char| c.is_ascii_digit());
            let n;
            if c.is_ascii_alphabetic() || c == '_' {
                n = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
                out.push((Tok::Ident(rest[..n].into()), pos));
            } else if c.is_ascii_digit() || (c == '.' && digit_next) {
                let (t, len) = number(rest).ok_or_else(|| Fail { pos: Some(pos), message: format!("数写错了：{}", head(rest)), unsupported: false })?;
                n = len;
                out.push((t, pos));
            } else if let Some(op) = OPS.iter().find(|o| rest.starts_with(**o)) {
                n = op.len();
                out.push((Tok::P(op), pos));
            } else {
                return fail(pos, format!("不认识的字符 {c:?}"));
            }
            rest = &rest[n..];
        }
    }
    out.push((Tok::End, text.lines.len().saturating_sub(1) as Pos));
    Ok(out)
}

fn head(s: &str) -> &str {
    &s[..s.find(char::is_whitespace).unwrap_or(s.len())]
}

fn number(s: &str) -> Option<(Tok, usize)> {
    let b = s.as_bytes();
    let run = |from: usize, f: fn(&u8) -> bool| from + b[from..].iter().take_while(|c| f(c)).count();
    let end = |n: usize| b.get(n).is_none_or(|c| !c.is_ascii_alphanumeric() && *c != b'_');
    // 十六进制
    if s.starts_with("0x") || s.starts_with("0X") {
        let n = run(2, u8::is_ascii_hexdigit);
        let v = u32::from_str_radix(&s[2..n], 16).ok()?;
        let u = matches!(b.get(n), Some(b'u' | b'U'));
        return end(n + u as usize).then_some((if u { Tok::Uint(v) } else { Tok::Int(v as i32) }, n + u as usize));
    }
    let mut n = run(0, u8::is_ascii_digit);
    let whole = n;
    let mut float = false;
    if b.get(n) == Some(&b'.') {
        float = true;
        n = run(n + 1, u8::is_ascii_digit);
    }
    if let Some(b'e' | b'E') = b.get(n) {
        let sign = matches!(b.get(n + 1), Some(b'+' | b'-')) as usize;
        let e = run(n + 1 + sign, u8::is_ascii_digit);
        if e > n + 1 + sign {
            float = true;
            n = e;
        }
    }
    let digits = &s[..n];
    if let Some(b'f' | b'F') = b.get(n) {
        float = true;
        n += 1;
    } else if s[n..].starts_with("lf") || s[n..].starts_with("LF") {
        float = true;
        n += 2;
    }
    if float {
        return end(n).then_some((Tok::Float(digits.parse().ok()?), n));
    }
    let v = if whole > 1 && b[0] == b'0' { u32::from_str_radix(digits, 8).ok()? } else { digits.parse::<u32>().ok()? };
    let u = matches!(b.get(n), Some(b'u' | b'U'));
    n += u as usize;
    end(n).then_some((if u { Tok::Uint(v) } else { Tok::Int(v as i32) }, n))
}

// ───────────────────────── 语法树 ─────────────────────────

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: Kind,
    pub pos: Pos,
    depth: u32,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Int(i32),
    Uint(u32),
    Float(f32),
    Bool(bool),
    Name(Name),
    /// 前缀运算：`-`、`+`、`!`、`~`
    Unary(&'static str, Box<Expr>),
    /// `++`、`--`；真是前缀的
    Step(&'static str, bool, Box<Expr>),
    Binary(&'static str, Box<Expr>, Box<Expr>),
    /// `=` 是 `""`，`+=` 是 `"+"`
    Assign(&'static str, Box<Expr>, Box<Expr>),
    Select(Box<Expr>, Box<Expr>, Box<Expr>),
    Comma(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Member(Box<Expr>, Name),
    /// `x.length()`
    Length(Box<Expr>),
    /// 函数调用，或者结构体的构造
    Call(Name, Vec<Expr>),
    /// 内置类型和数组的构造
    Construct(TypeRef, Vec<Expr>),
    /// `{a, b}`
    List(Vec<Expr>),
}

/// 写出来的类型。`dims` 从外到里，`None` 是没写长度。
#[derive(Clone, Debug)]
pub struct TypeRef {
    pub name: Name,
    pub dims: Vec<Option<Expr>>,
    pub pos: Pos,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    #[default]
    None,
    Const,
    In,
    Out,
    InOut,
    Uniform,
    Buffer,
    Shared,
    Attribute,
    Varying,
}

#[derive(Clone, Debug, Default)]
pub struct Qualifiers {
    pub storage: Storage,
    pub is_const: bool,
    pub flat: bool,
    pub noperspective: bool,
    pub location: Option<Expr>,
    /// `layout(…)` 里的其余几项
    pub layout: Vec<(Name, Option<Expr>)>,
}

#[derive(Clone, Debug)]
pub struct Var {
    pub name: Name,
    pub ty: TypeRef,
    pub init: Option<Expr>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: Name,
    pub ty: TypeRef,
    pub storage: Storage,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: Name,
    pub ret: TypeRef,
    pub params: Vec<Param>,
    pub body: Vec<Stmt>,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub struct Struct {
    pub name: Name,
    pub fields: Vec<(Name, TypeRef)>,
}

#[derive(Clone, Debug)]
pub struct Global {
    pub quals: Qualifiers,
    pub var: Var,
}

/// `uniform Name { … } instance;`
#[derive(Clone, Debug)]
pub struct Block {
    pub quals: Qualifiers,
    pub fields: Struct,
    pub instance: Option<(Name, Vec<Option<Expr>>)>,
}

#[derive(Clone, Debug, Default)]
pub struct Unit {
    pub structs: Vec<Struct>,
    pub globals: Vec<Global>,
    pub blocks: Vec<Block>,
    pub functions: Vec<Function>,
    /// `layout(…) in;`、`layout(…) out;`
    pub layouts: Vec<Qualifiers>,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub pos: Pos,
}

#[derive(Clone, Debug)]
pub enum StmtKind {
    Decl(bool, Vec<Var>),
    Expr(Expr),
    Block(Vec<Stmt>),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
    For(Option<Box<Stmt>>, Option<Expr>, Option<Expr>, Box<Stmt>),
    While(Expr, Box<Stmt>),
    DoWhile(Box<Stmt>, Expr),
    /// 一段一段的；`None` 是 `default`
    Switch(Expr, Vec<(Vec<Option<Expr>>, Vec<Stmt>)>),
    Break,
    Continue,
    Return(Option<Expr>),
    Discard,
    Empty,
}

// ───────────────────────── 解析 ─────────────────────────

struct Parser {
    toks: Vec<(Tok, Pos)>,
    at: usize,
    nest: u32,
    structs: HashSet<Name>,
    unit: Unit,
    /// 没有名字的结构体的编号
    anonymous: u32,
}

pub fn parse(text: &Text) -> Res<Unit> {
    let mut p = Parser { toks: lex(text)?, at: 0, nest: 0, structs: HashSet::new(), unit: Unit::default(), anonymous: 0 };
    while *p.peek() != Tok::End {
        p.external()?;
    }
    Ok(p.unit)
}

/// 单独一个表达式，给内置量的替换用。
pub fn parse_expr(source: &str) -> Res<Expr> {
    let mut p = Parser { toks: lex(&Text::new("内置", source))?, at: 0, nest: 0, structs: HashSet::new(), unit: Unit::default(), anonymous: 0 };
    p.expr()
}

/// 内置类型的名字。
pub fn is_builtin_type(n: &str) -> bool {
    if matches!(n, "void" | "bool" | "int" | "uint" | "float" | "double") {
        return true;
    }
    let digit = |s: &str| matches!(s, "2" | "3" | "4");
    if let Some(s) = ["vec", "ivec", "uvec", "bvec", "dvec"].iter().find_map(|p| n.strip_prefix(p)) {
        return digit(s);
    }
    if let Some(s) = n.strip_prefix("mat").or_else(|| n.strip_prefix("dmat")) {
        return digit(s) || s.split_once('x').is_some_and(|(a, b)| digit(a) && digit(b));
    }
    let t = [&n[1..], n][n.starts_with("sampler") as usize | n.starts_with("image") as usize];
    n.is_ascii() && (t == n || n.starts_with(['i', 'u'])) && ["sampler", "image"].iter().filter_map(|p| t.strip_prefix(p)).any(|s| {
        ["1D", "2D", "3D", "Cube", "2DRect", "Buffer", "1DArray", "2DArray", "CubeArray", "2DMS", "2DMSArray"].contains(&s.strip_suffix("Shadow").unwrap_or(s))
    })
}

fn precedence(op: &str) -> Option<u32> {
    Some(match op {
        "||" => 1,
        "^^" => 2,
        "&&" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "==" | "!=" => 7,
        "<" | ">" | "<=" | ">=" => 8,
        "<<" | ">>" => 9,
        "+" | "-" => 10,
        "*" | "/" | "%" => 11,
        _ => return None,
    })
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.at].0
    }

    fn ahead(&self, n: usize) -> &Tok {
        &self.toks[(self.at + n).min(self.toks.len() - 1)].0
    }

    fn pos(&self) -> Pos {
        self.toks[self.at].1
    }

    fn bump(&mut self) {
        self.at = (self.at + 1).min(self.toks.len() - 1);
    }

    fn eat(&mut self, p: &str) -> bool {
        let yes = matches!(self.peek(), Tok::P(x) if *x == p);
        if yes {
            self.bump();
        }
        yes
    }

    fn found(&self) -> String {
        match self.peek() {
            Tok::Ident(n) => n.to_string(),
            Tok::Int(v) => v.to_string(),
            Tok::Uint(v) => format!("{v}u"),
            Tok::Float(v) => format!("{v:?}"),
            Tok::P(p) => p.to_string(),
            Tok::End => "文件末尾".into(),
        }
    }

    fn expect(&mut self, p: &str) -> Res<()> {
        if self.eat(p) {
            return Ok(());
        }
        // 缺分号之类的，位置指到前一个记号更有用
        let pos = if matches!(p, ";" | ")") && self.at > 0 { self.toks[self.at - 1].1 } else { self.pos() };
        fail(pos, format!("这里应该是 {p}，得到 {}", self.found()))
    }

    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Ident(n) if &**n == w)
    }

    fn eat_word(&mut self, w: &str) -> bool {
        let yes = self.word(w);
        if yes {
            self.bump();
        }
        yes
    }

    fn ident(&mut self) -> Res<Name> {
        match self.peek().clone() {
            Tok::Ident(n) => {
                // 翻译器自己用的名字，照 TransformPatcher 不让包用
                if n.starts_with("iris_") || &*n == "irisMain" || n.starts_with("moj_import") {
                    return fail(self.pos(), format!("名字 {n} 是保留的"));
                }
                self.bump();
                Ok(n)
            }
            _ => fail(self.pos(), format!("这里应该是名字，得到 {}", self.found())),
        }
    }

    /// 递归的地方都从这里进，层数有上限。
    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Res<T>) -> Res<T> {
        if self.nest >= MAX_NEST {
            return fail(self.pos(), format!("嵌套超过 {MAX_NEST} 层"));
        }
        self.nest += 1;
        let r = f(self);
        self.nest -= 1;
        r
    }

    // ── 表达式 ──

    fn node(&self, kind: Kind, pos: Pos) -> Res<Expr> {
        let many = |v: &[Expr]| v.iter().map(|e| e.depth).max().unwrap_or(0);
        let depth = 1 + match &kind {
            Kind::Int(_) | Kind::Uint(_) | Kind::Float(_) | Kind::Bool(_) | Kind::Name(_) => 0,
            Kind::Unary(_, a) | Kind::Step(_, _, a) | Kind::Member(a, _) | Kind::Length(a) => a.depth,
            Kind::Binary(_, a, b) | Kind::Assign(_, a, b) | Kind::Index(a, b) => a.depth.max(b.depth),
            Kind::Select(a, b, c) => a.depth.max(b.depth).max(c.depth),
            Kind::Comma(v) | Kind::Call(_, v) | Kind::Construct(_, v) | Kind::List(v) => many(v),
        };
        if depth > MAX_DEPTH {
            return fail(pos, "表达式太长");
        }
        Ok(Expr { kind, pos, depth })
    }

    fn expr(&mut self) -> Res<Expr> {
        let pos = self.pos();
        let first = self.assign()?;
        if !matches!(self.peek(), Tok::P(",")) {
            return Ok(first);
        }
        let mut v = vec![first];
        while self.eat(",") {
            v.push(self.assign()?);
        }
        self.node(Kind::Comma(v), pos)
    }

    fn assign(&mut self) -> Res<Expr> {
        self.deeper(|p| {
            let pos = p.pos();
            let left = p.binary(0)?;
            if p.eat("?") {
                let a = p.expr()?;
                p.expect(":")?;
                let b = p.assign()?;
                return p.node(Kind::Select(left.into(), a.into(), b.into()), pos);
            }
            let Tok::P(op) = p.peek() else { return Ok(left) };
            let op = match *op {
                "=" => "",
                "+=" => "+",
                "-=" => "-",
                "*=" => "*",
                "/=" => "/",
                "%=" => "%",
                "&=" => "&",
                "|=" => "|",
                "^=" => "^",
                "<<=" => "<<",
                ">>=" => ">>",
                _ => return Ok(left),
            };
            p.bump();
            let right = p.assign()?;
            p.node(Kind::Assign(op, left.into(), right.into()), pos)
        })
    }

    fn binary(&mut self, min: u32) -> Res<Expr> {
        let pos = self.pos();
        let mut left = self.unary()?;
        while let Tok::P(op) = *self.peek() {
            let Some(prec) = precedence(op).filter(|p| *p > min) else { break };
            self.bump();
            let right = self.deeper(|p| p.binary(prec))?;
            left = self.node(Kind::Binary(op, left.into(), right.into()), pos)?;
        }
        Ok(left)
    }

    fn unary(&mut self) -> Res<Expr> {
        let pos = self.pos();
        if let Tok::P(op @ ("-" | "+" | "!" | "~" | "++" | "--")) = *self.peek() {
            self.bump();
            let e = Box::new(self.deeper(|p| p.unary())?);
            let kind = if op.len() == 2 { Kind::Step(op, true, e) } else { Kind::Unary(op, e) };
            return self.node(kind, pos);
        }
        self.postfix()
    }

    fn args(&mut self) -> Res<Vec<Expr>> {
        let mut v = Vec::new();
        if self.eat(")") {
            return Ok(v);
        }
        if self.word("void") && *self.ahead(1) == Tok::P(")") {
            self.bump();
            self.bump();
            return Ok(v);
        }
        loop {
            v.push(self.assign()?);
            if self.eat(")") {
                return Ok(v);
            }
            self.expect(",")?;
        }
    }

    fn postfix(&mut self) -> Res<Expr> {
        let pos = self.pos();
        let mut e = match self.peek().clone() {
            Tok::Int(v) => {
                self.bump();
                self.node(Kind::Int(v), pos)?
            }
            Tok::Uint(v) => {
                self.bump();
                self.node(Kind::Uint(v), pos)?
            }
            Tok::Float(v) => {
                self.bump();
                self.node(Kind::Float(v), pos)?
            }
            Tok::P("(") => {
                self.bump();
                let e = self.expr()?;
                self.expect(")")?;
                e
            }
            Tok::P("{") => {
                self.bump();
                let mut v = Vec::new();
                while !self.eat("}") {
                    v.push(self.assign()?);
                    if !self.eat(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                self.node(Kind::List(v), pos)?
            }
            Tok::Ident(n) if &*n == "true" || &*n == "false" => {
                self.bump();
                self.node(Kind::Bool(&*n == "true"), pos)?
            }
            Tok::Ident(n) => {
                let next = self.ahead(1).clone();
                let ty = is_builtin_type(&n) || self.structs.contains(&n);
                if ty && (next == Tok::P("[") || (next == Tok::P("(") && is_builtin_type(&n))) {
                    let ty = self.type_ref()?;
                    self.expect("(")?;
                    let args = self.args()?;
                    self.node(Kind::Construct(ty, args), pos)?
                } else {
                    self.bump();
                    if self.eat("(") {
                        let args = self.args()?;
                        self.node(Kind::Call(n, args), pos)?
                    } else {
                        self.node(Kind::Name(n), pos)?
                    }
                }
            }
            _ => return fail(pos, format!("这里应该是表达式，得到 {}", self.found())),
        };
        loop {
            let pos = self.pos();
            if self.eat("[") {
                let i = self.expr()?;
                self.expect("]")?;
                e = self.node(Kind::Index(e.into(), i.into()), pos)?;
            } else if self.eat(".") {
                let Tok::Ident(m) = self.peek().clone() else {
                    return fail(self.pos(), format!("点后面应该是成员名，得到 {}", self.found()));
                };
                self.bump();
                if &*m == "length" && self.eat("(") {
                    self.expect(")")?;
                    e = self.node(Kind::Length(e.into()), pos)?;
                } else {
                    e = self.node(Kind::Member(e.into(), m), pos)?;
                }
            } else if let Tok::P(op @ ("++" | "--")) = *self.peek() {
                self.bump();
                e = self.node(Kind::Step(op, false, e.into()), pos)?;
            } else {
                return Ok(e);
            }
        }
    }

    // ── 类型和声明 ──

    fn dims(&mut self) -> Res<Vec<Option<Expr>>> {
        let mut v = Vec::new();
        while self.eat("[") {
            if self.eat("]") {
                v.push(None);
            } else {
                // 长度要是常量，用不到逗号和赋值
                v.push(Some(self.assign()?));
                self.expect("]")?;
            }
        }
        Ok(v)
    }

    fn type_ref(&mut self) -> Res<TypeRef> {
        let pos = self.pos();
        if self.word("struct") {
            let s = self.struct_body()?;
            let name = s.name.clone();
            self.unit.structs.push(s);
            return Ok(TypeRef { name, dims: self.dims()?, pos });
        }
        let name = self.ident()?;
        if !is_builtin_type(&name) && !self.structs.contains(&name) {
            if &*name == "atomic_uint" {
                return Err(Fail { pos: Some(pos), message: "原子计数器 atomic_uint".into(), unsupported: true });
            }
            return fail(pos, format!("不认识的类型 {name}"));
        }
        Ok(TypeRef { name, dims: self.dims()?, pos })
    }

    /// `struct 名字 { … }`，不含后面的声明。
    fn struct_body(&mut self) -> Res<Struct> {
        self.bump();
        let name = if matches!(self.peek(), Tok::P("{")) {
            self.anonymous += 1;
            format!("anonymous{}", self.anonymous).into()
        } else {
            self.ident()?
        };
        let s = Struct { name: name.clone(), fields: self.fields()? };
        self.structs.insert(name);
        Ok(s)
    }

    fn fields(&mut self) -> Res<Vec<(Name, TypeRef)>> {
        self.deeper(|p| {
            p.expect("{")?;
            let mut fields = Vec::new();
            while !p.eat("}") {
                p.qualifiers()?;
                let ty = p.type_ref()?;
                loop {
                    let name = p.ident()?;
                    fields.push((name, p.suffixed(&ty)?));
                    if !p.eat(",") {
                        break;
                    }
                }
                p.expect(";")?;
            }
            Ok(fields)
        })
    }

    /// 名字后面的 `[n]` 在类型的 `[m]` 外面：`float[3] b[2]` 是 2 个 `float[3]`。
    fn suffixed(&mut self, ty: &TypeRef) -> Res<TypeRef> {
        let mut dims = self.dims()?;
        dims.extend(ty.dims.iter().cloned());
        Ok(TypeRef { dims, ..ty.clone() })
    }

    /// 现在的记号是不是限定词。`sample`、`flat` 这些后面跟着名字才算，单独出现可能是变量名。
    fn at_qualifier(&self) -> bool {
        let Tok::Ident(n) = self.peek() else { return false };
        match &**n {
            "const" | "in" | "out" | "inout" | "uniform" | "attribute" | "varying" | "layout" | "highp" | "mediump" | "lowp" | "invariant"
            | "centroid" | "precise" | "noperspective" => true,
            "flat" | "smooth" | "sample" | "patch" | "buffer" | "shared" | "coherent" | "volatile" | "restrict" | "readonly" | "writeonly" => {
                matches!(self.ahead(1), Tok::Ident(_))
            }
            _ => false,
        }
    }

    fn qualifiers(&mut self) -> Res<Qualifiers> {
        let mut q = Qualifiers::default();
        while self.at_qualifier() {
            let Tok::Ident(n) = self.peek().clone() else { break };
            self.bump();
            let set = |s: Storage, q: &mut Qualifiers| q.storage = s;
            match &*n {
                "const" => {
                    q.is_const = true;
                    if q.storage == Storage::None {
                        q.storage = Storage::Const;
                    }
                }
                "in" => set(Storage::In, &mut q),
                "out" => set(Storage::Out, &mut q),
                "inout" => set(Storage::InOut, &mut q),
                "uniform" => set(Storage::Uniform, &mut q),
                "buffer" => set(Storage::Buffer, &mut q),
                "shared" => set(Storage::Shared, &mut q),
                "attribute" => set(Storage::Attribute, &mut q),
                "varying" => set(Storage::Varying, &mut q),
                "flat" => q.flat = true,
                "noperspective" => q.noperspective = true,
                "layout" => {
                    self.expect("(")?;
                    while !self.eat(")") {
                        let key = self.ident()?;
                        if self.eat("=") {
                            let v = self.assign()?;
                            if &*key == "location" {
                                q.location = Some(v);
                            } else {
                                q.layout.push((key, Some(v)));
                            }
                        } else {
                            q.layout.push((key, None));
                        }
                        if !self.eat(",") {
                            self.expect(")")?;
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(q)
    }

    fn variables(&mut self, ty: &TypeRef, mut name: Name, mut pos: Pos) -> Res<Vec<Var>> {
        let mut out = Vec::new();
        loop {
            let ty = self.suffixed(ty)?;
            let init = if self.eat("=") { Some(self.assign()?) } else { None };
            out.push(Var { name, ty, init, pos });
            if !self.eat(",") {
                self.expect(";")?;
                return Ok(out);
            }
            pos = self.pos();
            name = self.ident()?;
        }
    }

    fn external(&mut self) -> Res<()> {
        if self.eat(";") {
            return Ok(());
        }
        // `precision highp float;`
        if self.eat_word("precision") {
            while !matches!(self.peek(), Tok::P(";") | Tok::End) {
                self.bump();
            }
            return self.expect(";");
        }
        let quals = self.qualifiers()?;
        // `layout(...) in;`、`const;`
        if self.eat(";") {
            self.unit.layouts.push(quals);
            return Ok(());
        }
        if let (Tok::Ident(n), Tok::P(next)) = (self.peek().clone(), self.ahead(1).clone()) {
            // `invariant gl_Position;`、`flat a, b;`
            if (next == ";" || next == ",") && !self.structs.contains(&n) {
                while !matches!(self.peek(), Tok::P(";") | Tok::End) {
                    self.bump();
                }
                return self.expect(";");
            }
            if next == "{" && &*n != "struct" {
                self.bump();
                let fields = Struct { name: n, fields: self.fields()? };
                let instance = if matches!(self.peek(), Tok::Ident(_)) { Some((self.ident()?, self.dims()?)) } else { None };
                self.expect(";")?;
                self.unit.blocks.push(Block { quals, fields, instance });
                return Ok(());
            }
        }
        let ty = self.type_ref()?;
        // 只定义结构体
        if self.eat(";") {
            return Ok(());
        }
        let pos = self.pos();
        let name = self.ident()?;
        if self.eat("(") {
            let params = self.params()?;
            if self.eat(";") {
                return Ok(());
            }
            self.expect("{")?;
            let body = self.block()?;
            self.unit.functions.push(Function { name, ret: ty, params, body, pos });
            return Ok(());
        }
        for var in self.variables(&ty, name, pos)? {
            self.unit.globals.push(Global { quals: quals.clone(), var });
        }
        Ok(())
    }

    fn params(&mut self) -> Res<Vec<Param>> {
        let mut v = Vec::new();
        if self.eat(")") {
            return Ok(v);
        }
        if self.word("void") && *self.ahead(1) == Tok::P(")") {
            self.bump();
            self.bump();
            return Ok(v);
        }
        loop {
            let q = self.qualifiers()?;
            let ty = self.type_ref()?;
            let name = if matches!(self.peek(), Tok::Ident(_)) { self.ident()? } else { "".into() };
            let ty = self.suffixed(&ty)?;
            v.push(Param { name, ty, storage: q.storage });
            if self.eat(")") {
                return Ok(v);
            }
            self.expect(",")?;
        }
    }

    // ── 语句 ──

    /// `{` 已经吃掉。
    fn block(&mut self) -> Res<Vec<Stmt>> {
        let mut v = Vec::new();
        while !self.eat("}") {
            if *self.peek() == Tok::End {
                return fail(self.pos(), "少了 }");
            }
            v.push(self.stmt()?);
        }
        Ok(v)
    }

    fn at_declaration(&self) -> bool {
        if self.at_qualifier() || self.word("struct") {
            return true;
        }
        let Tok::Ident(n) = self.peek() else { return false };
        match self.ahead(1) {
            Tok::Ident(_) => true,
            Tok::P("[") if is_builtin_type(n) || self.structs.contains(n) => {
                // `float[3] a;` 是声明，`float[3](…)` 是表达式：看配对的 ] 后面
                let (mut i, mut level) = (1, 0);
                loop {
                    match self.ahead(i) {
                        Tok::P("[") => level += 1,
                        Tok::P("]") => level -= 1,
                        Tok::End => return false,
                        _ => {}
                    }
                    i += 1;
                    if level == 0 && *self.ahead(i) != Tok::P("[") {
                        return matches!(self.ahead(i), Tok::Ident(_));
                    }
                }
            }
            _ => false,
        }
    }

    fn stmt(&mut self) -> Res<Stmt> {
        self.deeper(|p| {
            let pos = p.pos();
            Ok(Stmt { kind: p.stmt_kind()?, pos })
        })
    }

    fn condition(&mut self) -> Res<Expr> {
        self.expect("(")?;
        let c = self.expr()?;
        self.expect(")")?;
        Ok(c)
    }

    fn stmt_kind(&mut self) -> Res<StmtKind> {
        if self.eat(";") {
            return Ok(StmtKind::Empty);
        }
        if self.eat("{") {
            return Ok(StmtKind::Block(self.block()?));
        }
        let word = match self.peek() {
            Tok::Ident(n) => n.clone(),
            _ => "".into(),
        };
        match &*word {
            "if" => {
                self.bump();
                let c = self.condition()?;
                let yes = self.stmt()?.into();
                let no = if self.eat_word("else") { Some(self.stmt()?.into()) } else { None };
                return Ok(StmtKind::If(c, yes, no));
            }
            "for" => {
                self.bump();
                self.expect("(")?;
                let init = if self.eat(";") { None } else { Some(self.stmt()?.into()) };
                let cond = if self.eat(";") {
                    None
                } else {
                    let c = self.expr()?;
                    self.expect(";")?;
                    Some(c)
                };
                let step = if self.eat(")") {
                    None
                } else {
                    let s = self.expr()?;
                    self.expect(")")?;
                    Some(s)
                };
                return Ok(StmtKind::For(init, cond, step, self.stmt()?.into()));
            }
            "while" => {
                self.bump();
                let c = self.condition()?;
                return Ok(StmtKind::While(c, self.stmt()?.into()));
            }
            "do" => {
                self.bump();
                let body = self.stmt()?.into();
                if !self.eat_word("while") {
                    return fail(self.pos(), format!("do 后面应该是 while，得到 {}", self.found()));
                }
                let c = self.condition()?;
                self.expect(";")?;
                return Ok(StmtKind::DoWhile(body, c));
            }
            "switch" => {
                self.bump();
                let c = self.condition()?;
                self.expect("{")?;
                return Ok(StmtKind::Switch(c, self.cases()?));
            }
            "break" | "continue" | "discard" => {
                self.bump();
                self.expect(";")?;
                return Ok(match &*word {
                    "break" => StmtKind::Break,
                    "continue" => StmtKind::Continue,
                    _ => StmtKind::Discard,
                });
            }
            "return" => {
                self.bump();
                if self.eat(";") {
                    return Ok(StmtKind::Return(None));
                }
                let e = self.expr()?;
                self.expect(";")?;
                return Ok(StmtKind::Return(Some(e)));
            }
            _ => {}
        }
        if self.at_declaration() {
            let q = self.qualifiers()?;
            let ty = self.type_ref()?;
            if self.eat(";") {
                return Ok(StmtKind::Empty);
            }
            let pos = self.pos();
            let name = self.ident()?;
            // 函数里写的函数原型
            if self.eat("(") {
                self.params()?;
                self.expect(";")?;
                return Ok(StmtKind::Empty);
            }
            return Ok(StmtKind::Decl(q.is_const, self.variables(&ty, name, pos)?));
        }
        let e = self.expr()?;
        self.expect(";")?;
        Ok(StmtKind::Expr(e))
    }

    fn cases(&mut self) -> Res<Vec<(Vec<Option<Expr>>, Vec<Stmt>)>> {
        let mut out: Vec<(Vec<Option<Expr>>, Vec<Stmt>)> = Vec::new();
        while !self.eat("}") {
            let label = if self.eat_word("case") {
                Some(Some(self.expr()?))
            } else if self.word("default") && *self.ahead(1) == Tok::P(":") {
                self.bump();
                Some(None)
            } else {
                None
            };
            match (label, out.last_mut()) {
                (Some(l), last) => {
                    self.expect(":")?;
                    match last {
                        // 连着写的几个标签合成一段
                        Some(last) if last.1.is_empty() => last.0.push(l),
                        _ => out.push((vec![l], Vec::new())),
                    }
                }
                (None, _) if *self.peek() == Tok::End => return fail(self.pos(), "少了 }"),
                (None, None) => return fail(self.pos(), format!("switch 里应该先写 case，得到 {}", self.found())),
                (None, Some(_)) => {
                    let s = self.stmt()?;
                    if let Some(last) = out.last_mut() {
                        last.1.push(s);
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        let one = |s: &str| lex(&Text::new("a", s)).unwrap()[0].0.clone();
        assert_eq!(one("1.5e-3f"), Tok::Float(1.5e-3));
        assert_eq!(one(".5"), Tok::Float(0.5));
        assert_eq!(one("2.lf"), Tok::Float(2.0));
        assert_eq!(one("0xFFFFFFFFu"), Tok::Uint(u32::MAX));
        assert_eq!(one("4294967295"), Tok::Int(-1));
        assert_eq!(one("010"), Tok::Int(8));
        assert!(lex(&Text::new("a", "1.0abc")).is_err());
        // 名字只能是 ASCII；第二个字符以后也一样
        for bad in ["没写完", "a没"] {
            assert!(lex(&Text::new("a", bad)).unwrap_err().message.contains("不认识的字符 '没'"));
        }
    }

    #[test]
    fn declarations_and_expressions_are_told_apart() {
        let u = parse(&Text::new(
            "a",
            "struct S { float a, b[2]; } s;
void main() { S t; sample = 1.0; float[2] x[3]; float[2](1.0, 2.0); S(1.0, x[0]); sample vec2 q; flat = 2; }",
        ))
        .unwrap();
        let kinds: Vec<bool> = u.functions[0].body.iter().map(|s| matches!(s.kind, StmtKind::Decl(..))).collect();
        assert_eq!(kinds, [true, false, true, false, false, true, false]);
        assert_eq!((u.structs[0].fields.len(), u.globals.len()), (2, 1));
    }
}
