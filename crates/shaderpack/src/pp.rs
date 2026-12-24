//! C 预处理器，GLSL 和 properties 共用。
//! 行为照 Iris 用的 JCPP（net/irisshaders/iris/shaderpack/preprocessor/JcppProcessor.java），宏展开照 C 标准。

use crate::include::{Line, Text};
use crate::{Result, err};
use std::collections::HashMap;
use std::rc::Rc;

/// 一次预处理里宏展开产生的记号数上限（design.md D9）。
const MAX_TOKENS: usize = 4_000_000;
/// 输出的字节上限。
const MAX_BYTES: usize = 64 << 20;

/// 预处理 GLSL：去掉注释，执行指令，展开宏。`#version`、`#extension` 单独拿出来。
/// 每一行保留来源的文件和行号；空行去掉。`defines` 是环境宏。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preprocessed {
    /// 例如 `330 compatibility`，没写是 `None`
    pub version: Option<String>,
    /// 例如 `GL_ARB_shader_texture_lod : enable`
    pub extensions: Vec<String>,
    pub text: Text,
}

pub fn preprocess(source: &Text, defines: &[(String, String)]) -> Result<Preprocessed> {
    run(source, defines, Mode { splice: true, comments: false })
}

#[derive(Clone, Copy)]
pub(crate) struct Mode {
    /// 行尾的反斜杠接下一行（properties 里反斜杠留给后面的解析）
    pub splice: bool,
    /// 留下注释（找 `DRAWBUFFERS` 要用）
    pub comments: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Ident,
    Number,
    Space,
    Comment,
    Punct,
}

#[derive(Clone, Debug)]
struct Tok {
    kind: Kind,
    text: Rc<str>,
    /// 展开到这个记号的路上用过的宏，不再展开
    hide: Option<Rc<Hide>>,
    /// 参数代换后留下的空位，`##` 用
    paint: bool,
}

#[derive(Debug)]
struct Hide {
    name: Rc<str>,
    next: Option<Rc<Hide>>,
}

fn hidden(mut h: &Option<Rc<Hide>>, name: &str) -> bool {
    while let Some(x) = h {
        if &*x.name == name {
            return true;
        }
        h = &x.next;
    }
    false
}

struct Macro {
    /// `None` 是不带参数的
    params: Option<Vec<Rc<str>>>,
    body: Vec<Tok>,
}

/// `in_comment` 带着跨行块注释的状态。
fn tokenize(line: &str, in_comment: &mut bool, out: &mut Vec<Tok>) {
    let b = line.as_bytes();
    let mut i = 0;
    let mut push = |kind, s: &str| out.push(Tok { kind, text: s.into(), hide: None, paint: false });
    while i < b.len() {
        let start = i;
        if *in_comment {
            i = match line[i..].find("*/") {
                Some(e) => {
                    *in_comment = false;
                    i + e + 2
                }
                None => b.len(),
            };
            push(Kind::Comment, &line[start..i]);
            continue;
        }
        let c = b[i];
        if c.is_ascii_whitespace() {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            push(Kind::Space, " ");
        } else if c == b'_' || c.is_ascii_alphabetic() {
            while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
                i += 1;
            }
            push(Kind::Ident, &line[start..i]);
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            while i < b.len() && (matches!(b[i], b'_' | b'.') || b[i].is_ascii_alphanumeric()) {
                let exp = matches!(b[i], b'e' | b'E') && !line[start..i].starts_with("0x") && !line[start..i].starts_with("0X");
                i += 1;
                if exp && i < b.len() && matches!(b[i], b'+' | b'-') {
                    i += 1;
                }
            }
            push(Kind::Number, &line[start..i]);
        } else if line[i..].starts_with("//") {
            i = b.len();
            push(Kind::Comment, &line[start..]);
        } else if line[i..].starts_with("/*") {
            i += 2;
            *in_comment = true;
            push(Kind::Comment, "/*");
        } else {
            let two = line.get(i..i + 2).unwrap_or("");
            i += if matches!(two, "##" | "++" | "--" | "&&" | "||" | "==" | "!=" | "<=" | ">=" | "<<" | ">>") {
                2
            } else {
                line[i..].chars().next().map_or(1, |c| c.len_utf8())
            };
            push(Kind::Punct, &line[start..i]);
        }
    }
}

struct Pp<'a> {
    macros: HashMap<Rc<str>, Macro>,
    mode: Mode,
    budget: usize,
    /// 正在处理的行，报错用
    at: Option<&'a Line>,
}

impl Pp<'_> {
    fn fail<T>(&self, s: impl std::fmt::Display) -> Result<T> {
        match self.at {
            Some(l) => err(format!("{}:{}: {s}", l.file, l.line)),
            None => err(s.to_string()),
        }
    }

    fn define(&mut self, toks: &[Tok]) -> Result<()> {
        let toks: Vec<Tok> = toks.iter().filter(|t| t.kind != Kind::Comment).cloned().collect();
        let mut i = toks.iter().take_while(|t| t.kind == Kind::Space).count();
        let Some(name) = toks.get(i).filter(|t| t.kind == Kind::Ident).map(|t| t.text.clone()) else {
            return self.fail("#define 后面要有名字");
        };
        i += 1;
        let mut params = None;
        if toks.get(i).is_some_and(|t| &*t.text == "(") {
            let mut list = Vec::new();
            i += 1;
            loop {
                let Some(t) = toks.get(i) else { return self.fail("宏的参数表没有写完") };
                i += 1;
                match (t.kind, &*t.text) {
                    (Kind::Space, _) | (_, ",") => {}
                    (Kind::Ident, _) => list.push(t.text.clone()),
                    (_, ")") => break,
                    _ => return self.fail(format!("宏的参数表里有 {}", t.text)),
                }
            }
            params = Some(list);
        }
        let mut body = toks[i..].to_vec();
        while body.last().is_some_and(|t| t.kind == Kind::Space) {
            body.pop();
        }
        body.drain(..body.iter().take_while(|t| t.kind == Kind::Space).count());
        self.macros.insert(name, Macro { params, body });
        Ok(())
    }

    /// 展开一串记号。`more` 在带参数的宏的括号没合上时给出后面的行，没有了给 `None`。
    fn expand(&mut self, input: Vec<Tok>, more: &mut dyn FnMut() -> Option<Vec<Tok>>) -> Result<Vec<Tok>> {
        let mut out = Vec::with_capacity(input.len());
        // 倒着放，从尾巴取
        let mut work: Vec<Tok> = input.into_iter().rev().collect();
        while let Some(t) = work.pop() {
            if t.kind != Kind::Ident || hidden(&t.hide, &t.text) {
                out.push(t);
                continue;
            }
            if matches!(&*t.text, "__LINE__" | "__FILE__") {
                let line = if &*t.text == "__LINE__" { self.at.map_or(0, |l| l.line) } else { 0 };
                out.push(Tok { kind: Kind::Number, text: line.to_string().into(), hide: None, paint: false });
                continue;
            }
            let Some((name, m)) = self.macros.get_key_value(&t.text) else {
                out.push(t);
                continue;
            };
            let name = name.clone();
            let Some(params) = &m.params else {
                let hide = Some(Rc::new(Hide { name, next: t.hide.clone() }));
                let body = join(m.body.clone());
                self.budget = self.budget.saturating_sub(body.len() + 1);
                if self.budget == 0 {
                    return self.fail("宏展开得太多");
                }
                paint(body, &hide, &mut work);
                continue;
            };
            // 带参数的：后面（可以隔着空白和换行）是左括号才展开
            let params = params.clone();
            let body = m.body.clone();
            let mut skipped = Vec::new();
            let open = loop {
                match work.pop() {
                    Some(s) if matches!(s.kind, Kind::Space | Kind::Comment) => skipped.push(s),
                    Some(s) => {
                        let open = &*s.text == "(";
                        if !open {
                            work.push(s);
                        }
                        break open;
                    }
                    None => match more() {
                        Some(l) => work.extend(l.into_iter().rev()),
                        None => break false,
                    },
                }
            };
            if !open {
                out.push(t);
                work.extend(skipped.into_iter().rev());
                continue;
            }
            let mut args = vec![Vec::new()];
            let mut depth = 0;
            loop {
                let Some(s) = work.pop() else {
                    match more() {
                        Some(l) => {
                            work.extend(l.into_iter().rev());
                            continue;
                        }
                        None => return self.fail(format!("宏 {name} 的参数没有写完")),
                    }
                };
                match &*s.text {
                    "(" => depth += 1,
                    ")" if depth == 0 => break,
                    ")" => depth -= 1,
                    "," if depth == 0 => {
                        args.push(Vec::new());
                        continue;
                    }
                    _ => {}
                }
                if s.kind != Kind::Comment {
                    args.last_mut().unwrap().push(s);
                }
            }
            if params.is_empty() && args.len() == 1 && args[0].iter().all(|t| t.kind == Kind::Space) {
                args.clear();
            }
            if args.len() != params.len() {
                return self.fail(format!("宏 {name} 要 {} 个参数，给了 {} 个", params.len(), args.len()));
            }
            for a in &mut args {
                while a.last().is_some_and(|t| t.kind == Kind::Space) {
                    a.pop();
                }
                a.drain(..a.iter().take_while(|t| t.kind == Kind::Space).count());
            }
            let mut full: Vec<Option<Vec<Tok>>> = vec![None; args.len()];
            let mut done = Vec::new();
            let near = |i: usize, step: isize| {
                let mut j = i as isize + step;
                while body.get(j as usize).is_some_and(|t| t.kind == Kind::Space) {
                    j += step;
                }
                j >= 0 && body.get(j as usize).is_some_and(|t| &*t.text == "##")
            };
            for (i, b) in body.iter().enumerate() {
                let Some(p) = params.iter().position(|p| b.kind == Kind::Ident && *p == b.text) else {
                    done.push(b.clone());
                    continue;
                };
                // 挨着 ## 的参数不先展开
                if near(i, -1) || near(i, 1) {
                    if args[p].is_empty() {
                        done.push(Tok { kind: Kind::Space, text: "".into(), hide: None, paint: true });
                    }
                    done.extend(args[p].iter().cloned());
                } else {
                    if full[p].is_none() {
                        full[p] = Some(self.expand(args[p].clone(), &mut || None)?);
                    }
                    done.extend(full[p].iter().flatten().cloned());
                }
                if done.len() > self.budget {
                    return self.fail("宏展开得太多");
                }
            }
            let done = join(done);
            self.budget = self.budget.saturating_sub(done.len() + 1);
            if self.budget == 0 {
                return self.fail("宏展开得太多");
            }
            let hide = Some(Rc::new(Hide { name, next: t.hide.clone() }));
            paint(done, &hide, &mut work);
        }
        Ok(out)
    }

    /// `#if` 的条件。
    fn condition(&mut self, toks: &[Tok]) -> Result<bool> {
        // 先换掉 defined，再展开
        let mut list = Vec::new();
        let t: Vec<&Tok> = toks.iter().filter(|t| !matches!(t.kind, Kind::Space | Kind::Comment)).collect();
        let mut i = 0;
        while i < t.len() {
            if &*t[i].text == "defined" {
                let paren = t.get(i + 1).is_some_and(|x| &*x.text == "(");
                let Some(n) = t.get(i + 1 + paren as usize).filter(|n| n.kind == Kind::Ident) else {
                    return self.fail("defined 后面要有名字");
                };
                if paren && t.get(i + 3).is_none_or(|x| &*x.text != ")") {
                    return self.fail("defined 的括号没有合上");
                }
                let v = if self.macros.contains_key(&n.text) { "1" } else { "0" };
                list.push(Tok { kind: Kind::Number, text: v.into(), hide: None, paint: false });
                i += if paren { 4 } else { 2 };
            } else {
                list.push(t[i].clone());
                i += 1;
            }
        }
        let mut e = self.expand(list, &mut || None)?;
        e.retain(|t| !matches!(t.kind, Kind::Space | Kind::Comment));
        let mut c = Cond { t: &e, i: 0, depth: 0 };
        match c.binary(0) {
            Ok(v) if c.i == e.len() => Ok(v != 0),
            Ok(_) => self.fail(format!("条件里多出 {}", e[c.i].text)),
            Err(m) => self.fail(m),
        }
    }
}

/// 展开出来的记号加上不再展开的名字，倒着放进 `work`。名单是共用的，同一份只合并一次。
fn paint(toks: Vec<Tok>, hide: &Option<Rc<Hide>>, work: &mut Vec<Tok>) {
    let mut seen: HashMap<*const Hide, Option<Rc<Hide>>> = HashMap::new();
    work.extend(toks.into_iter().rev().map(|mut t| {
        t.hide = match &t.hide {
            None => hide.clone(),
            Some(h) => seen.entry(Rc::as_ptr(h)).or_insert_with(|| merge(&t.hide, hide)).clone(),
        };
        t
    }));
}

fn merge(a: &Option<Rc<Hide>>, b: &Option<Rc<Hide>>) -> Option<Rc<Hide>> {
    let mut out = b.clone();
    let mut h = a;
    while let Some(x) = h {
        if !hidden(&out, &x.name) {
            out = Some(Rc::new(Hide { name: x.name.clone(), next: out }));
        }
        h = &x.next;
    }
    out
}

/// 做 `##`。
fn join(toks: Vec<Tok>) -> Vec<Tok> {
    if !toks.iter().any(|t| &*t.text == "##" || t.paint) {
        return toks;
    }
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut it = toks.into_iter().peekable();
    while let Some(t) = it.next() {
        if &*t.text != "##" {
            out.push(t);
            continue;
        }
        while out.last().is_some_and(|t| t.kind == Kind::Space && !t.paint) {
            out.pop();
        }
        while it.peek().is_some_and(|t| t.kind == Kind::Space && !t.paint) {
            it.next();
        }
        let (Some(l), Some(r)) = (out.pop(), it.next()) else { continue };
        let text = format!("{}{}", l.text, r.text);
        let hide = merge(&l.hide, &r.hide);
        let mut again = Vec::new();
        tokenize(&text, &mut false, &mut again);
        out.extend(again.into_iter().map(|t| Tok { hide: hide.clone(), ..t }));
    }
    out.retain(|t| !t.paint);
    out
}

struct Cond<'a> {
    t: &'a [Tok],
    i: usize,
    depth: u32,
}

type CondResult = std::result::Result<i64, String>;

impl Cond<'_> {
    fn peek(&self) -> &str {
        self.t.get(self.i).map_or("", |t| &t.text)
    }

    fn unary(&mut self) -> CondResult {
        self.depth += 1;
        if self.depth > 256 {
            return Err("条件嵌套太深".into());
        }
        let Some(t) = self.t.get(self.i) else { return Err("条件没有写完".into()) };
        self.i += 1;
        let v = match (t.kind, &*t.text) {
            (_, "!") => (self.unary()? == 0) as i64,
            (_, "-") => self.unary()?.wrapping_neg(),
            (_, "+") => self.unary()?,
            (_, "~") => !self.unary()?,
            (_, "(") => {
                let v = self.binary(0)?;
                if self.peek() != ")" {
                    return Err("条件的括号没有合上".into());
                }
                self.i += 1;
                v
            }
            (Kind::Ident, _) => 0,
            (Kind::Number, n) => number(n).ok_or_else(|| format!("条件里的数认不出：{n}"))?,
            (_, x) => return Err(format!("条件里有认不出的 {x}")),
        };
        self.depth -= 1;
        Ok(v)
    }

    fn binary(&mut self, min: u32) -> CondResult {
        let mut l = self.unary()?;
        loop {
            let op = self.peek().to_string();
            let p = match op.as_str() {
                "||" => 1,
                "&&" => 2,
                "|" => 3,
                "^" => 4,
                "&" => 5,
                "==" | "!=" => 6,
                "<" | ">" | "<=" | ">=" => 7,
                "<<" | ">>" => 8,
                "+" | "-" => 9,
                "*" | "/" | "%" => 10,
                _ => return Ok(l),
            };
            if p <= min {
                return Ok(l);
            }
            self.i += 1;
            let r = self.binary(p)?;
            l = match op.as_str() {
                "||" => (l != 0 || r != 0) as i64,
                "&&" => (l != 0 && r != 0) as i64,
                "|" => l | r,
                "^" => l ^ r,
                "&" => l & r,
                "==" => (l == r) as i64,
                "!=" => (l != r) as i64,
                "<" => (l < r) as i64,
                ">" => (l > r) as i64,
                "<=" => (l <= r) as i64,
                ">=" => (l >= r) as i64,
                "<<" => l.wrapping_shl(r as u32),
                ">>" => l.wrapping_shr(r as u32),
                "+" => l.wrapping_add(r),
                "-" => l.wrapping_sub(r),
                "*" => l.wrapping_mul(r),
                _ if r == 0 => return Err("条件里除以 0".into()),
                "/" => l.wrapping_div(r),
                _ => l.wrapping_rem(r),
            };
        }
    }
}

/// 整数；小数照 JCPP 去掉小数部分。
fn number(s: &str) -> Option<i64> {
    let t = s.trim_end_matches(['u', 'U', 'l', 'L']);
    if let Some(h) = t.strip_prefix("0x").or(t.strip_prefix("0X")) {
        return i64::from_str_radix(h, 16).ok();
    }
    if t.len() > 1 && t.starts_with('0') && t.bytes().all(|b| b.is_ascii_digit()) {
        return i64::from_str_radix(t, 8).ok();
    }
    t.parse().ok().or_else(|| t.trim_end_matches(['f', 'F']).parse::<f64>().ok().map(|f| f as i64))
}

pub(crate) fn run(source: &Text, defines: &[(String, String)], mode: Mode) -> Result<Preprocessed> {
    let mut pp = Pp { macros: HashMap::new(), mode, budget: MAX_TOKENS, at: None };
    for (k, v) in defines {
        let mut t = Vec::new();
        tokenize(&format!("{k} {v}"), &mut false, &mut t);
        pp.define(&t)?;
    }
    let mut out = Preprocessed::default();
    let mut bytes = 0;
    let mut in_comment = false;
    // 每层 #if：这一支要不要、前面有没有哪一支成立过、见过 #else 没有
    let mut ifs: Vec<(bool, bool, bool)> = Vec::new();
    let lines = &source.lines;
    let mut n = 0;
    while n < lines.len() {
        let at = &lines[n];
        pp.at = Some(at);
        let text = logical(lines, &mut n, pp.mode.splice);
        let mut toks = Vec::new();
        let starts_in_comment = in_comment;
        tokenize(&text, &mut in_comment, &mut toks);
        let active = ifs.last().is_none_or(|i| i.0);
        let first = toks.iter().position(|t| !matches!(t.kind, Kind::Space | Kind::Comment));
        if !starts_in_comment && first.is_some_and(|f| &*toks[f].text == "#") {
            let rest = &toks[first.unwrap() + 1..];
            let d = rest.iter().position(|t| t.kind != Kind::Space).unwrap_or(rest.len());
            let name = rest.get(d).map_or("", |t| &t.text).to_string();
            let args = &rest[(d + 1).min(rest.len())..];
            let word = args.iter().find(|t| t.kind == Kind::Ident).map(|t| t.text.clone());
            match name.as_str() {
                "if" | "ifdef" | "ifndef" => {
                    let v = active
                        && match name.as_str() {
                            "if" => pp.condition(args)?,
                            d => match word {
                                Some(w) => pp.macros.contains_key(&w) == (d == "ifdef"),
                                None => return pp.fail(format!("#{d} 后面要有名字")),
                            },
                        };
                    ifs.push((v, v || !active, false));
                }
                "elif" => {
                    let outer = ifs.len() < 2 || ifs[ifs.len() - 2].0;
                    let Some(&(_, taken, seen)) = ifs.last() else { return pp.fail("#elif 前面没有 #if") };
                    if seen {
                        return pp.fail("#elif 在 #else 后面");
                    }
                    let v = outer && !taken && pp.condition(args)?;
                    *ifs.last_mut().unwrap() = (v, taken || v, false);
                }
                "else" => {
                    let outer = ifs.len() < 2 || ifs[ifs.len() - 2].0;
                    let Some(i) = ifs.last_mut() else { return pp.fail("#else 前面没有 #if") };
                    if i.2 {
                        return pp.fail("一个 #if 有两个 #else");
                    }
                    *i = (outer && !i.1, true, true);
                }
                "endif" => {
                    if ifs.pop().is_none() {
                        return pp.fail("#endif 前面没有 #if");
                    }
                }
                _ if !active => {}
                "define" => pp.define(args)?,
                "undef" => {
                    if let Some(w) = word {
                        pp.macros.remove(&w);
                    }
                }
                "version" => out.version = Some(plain(args)),
                "extension" => out.extensions.push(plain(args)),
                "error" => return pp.fail(format!("#error {}", plain(args))),
                // #pragma、#line、写错的指令：不管（照 Iris 的监听器）
                _ => {}
            }
            // 指令行后面的注释里也可能写着 DRAWBUFFERS
            if !(active && pp.mode.comments) {
                continue;
            }
            toks.retain(|t| t.kind == Kind::Comment);
        } else if !active {
            continue;
        }
        if !pp.mode.comments {
            for t in &mut toks {
                if t.kind == Kind::Comment {
                    *t = Tok { kind: Kind::Space, text: " ".into(), hide: None, paint: false };
                }
            }
        }
        let quick = !toks.iter().any(|t| t.kind == Kind::Ident && (pp.macros.contains_key(&t.text) || t.text.starts_with("__")));
        if !quick {
            let comments = pp.mode.comments;
            let splice = pp.mode.splice;
            let mut more = || {
                // 参数跨行；碰到指令就停
                let next = lines.get(n)?;
                if in_comment || next.text.trim_start().starts_with('#') {
                    return None;
                }
                let text = logical(lines, &mut n, splice);
                let mut t = vec![Tok { kind: Kind::Space, text: " ".into(), hide: None, paint: false }];
                tokenize(&text, &mut in_comment, &mut t);
                if !comments {
                    t.retain(|t| t.kind != Kind::Comment);
                }
                Some(t)
            };
            toks = pp.expand(toks, &mut more)?;
        }
        let mut s = String::with_capacity(text.len());
        let mut last: Option<&Tok> = None;
        for t in &toks {
            // 宏展开后挨在一起的两个记号不能粘成一个
            let word = |t: &Tok| matches!(t.kind, Kind::Ident | Kind::Number);
            if pp.mode.splice && last.is_some_and(|l| (word(l) && word(t)) || (l.kind == Kind::Punct && l.text == t.text && matches!(&*t.text, "+" | "-" | "&" | "|" | "/"))) {
                s.push(' ');
            }
            if !(t.kind == Kind::Space && last.is_some_and(|l| l.kind == Kind::Space)) {
                s.push_str(&t.text);
            }
            last = Some(t);
        }
        let s = s.trim();
        if !s.is_empty() {
            bytes += s.len();
            if bytes > MAX_BYTES {
                return pp.fail("预处理后太长");
            }
            out.text.lines.push(Line { text: s.into(), file: at.file.clone(), line: at.line });
        }
    }
    // 少写 #endif：JCPP 只警告
    Ok(out)
}

/// 取一行，接上行尾反斜杠后面的行，`n` 走到下一行。
fn logical(lines: &[Line], n: &mut usize, splice: bool) -> String {
    let mut text = lines[*n].text.replace('\0', "");
    *n += 1;
    while splice && text.ends_with('\\') {
        text.pop();
        let Some(l) = lines.get(*n) else { break };
        text.push_str(&l.text);
        *n += 1;
    }
    text
}

fn plain(toks: &[Tok]) -> String {
    toks.iter().filter(|t| t.kind != Kind::Comment).map(|t| &*t.text).collect::<String>().trim().to_string()
}

/// 预处理 properties 文件（PropertiesPreprocessor.java）：执行条件，展开宏，注释行去掉，反斜杠留着。
/// 开着的布尔选项是定义成 1 的宏，关着的没有定义；`options` 给字符串选项的值。
pub fn properties(file: &str, text: &str, defines: &[(String, String)], options: &crate::OptionSet) -> Result<String> {
    let mut all: Vec<(String, String)> = Vec::new();
    let one = |v: &str| if v.is_empty() { "1".to_string() } else { v.to_string() };
    all.extend(options.defs.keys().filter(|n| options.flag(n)).map(|n| (n.clone(), "1".into())));
    all.extend(defines.iter().map(|(k, v)| (k.clone(), one(v))));
    for (n, d) in &options.defs {
        if matches!(d.kind, crate::OptionKind::String { .. }) {
            all.push((n.clone(), options.value(n).unwrap_or_default()));
        }
    }
    const WORDS: &[&str] = &["define", "elif", "else", "endif", "error", "if", "undef", "warning", "pragma", "line", "include", "import"];
    let mut t = Text::new(file, text);
    for l in &mut t.lines {
        let s = l.text.trim();
        l.text = match s.strip_prefix('#') {
            Some(d) if WORDS.iter().any(|w| d.starts_with(w)) => s.into(),
            Some(_) => String::new(),
            None => s.replace('#', ""),
        };
    }
    Ok(run(&t, &all, Mode { splice: false, comments: true })?.text.plain())
}

/// 预处理 GLSL，留着注释，给 `DRAWBUFFERS` 一类的约定用。
pub(crate) fn with_comments(source: &Text, defines: &[(String, String)]) -> Result<String> {
    Ok(run(source, defines, Mode { splice: true, comments: true })?.text.plain())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pp(s: &str) -> String {
        let r = preprocess(&Text::new("t", s), &[("ENV".into(), "7".into()), ("FLAG".into(), "".into())]);
        r.map(|p| p.text.plain()).unwrap_or_else(|e| e.0)
    }

    #[test]
    fn macros() {
        assert_eq!(pp("#define F(a, b) a + b*ENV\nF(1,\n (2,3)) F"), "1 + (2,3)*7 F\n");
        assert_eq!(pp("#define A B\n#define B A\nA B"), "A B\n");
        assert_eq!(pp("#define C(a) x##a\n#define E C(1)\nE C() C(E)"), "x1 x xE\n");
        assert_eq!(pp("#define G(x) (x)\nG(G(2)) -G(-1)"), "((2)) -(-1)\n");
        assert_eq!(pp("#define N -1\na-N"), "a- -1\n");
        // 标准里的例子：结果里的宏名连着后面的括号再展开
        assert_eq!(pp("#define f(a) a*g\n#define g(a) f(a)\nf(2)(9)"), "2*f(9)\n");
    }

    #[test]
    fn conditions() {
        let t = "#if defined FLAG && (ENV + 1) * 2 > 15 && !defined(NO)\nyes\n#elif 1\nno\n#else\nno\n#endif\n#ifdef NO\n#if BAD(\n#endif\n#else\nok\n#endif";
        assert_eq!(pp(t), "yes\nok\n");
        assert_eq!(pp("x\n#if (1\n#endif"), "t:2: 条件的括号没有合上");
        assert_eq!(pp("a /* b\n#define A 1\n*/ c // d\nA"), "a\nc\nA\n");
    }

    #[test]
    fn exponential_macros_stop() {
        let mut s = String::from("#define A0 x x\n");
        for i in 1..60 {
            s += &format!("#define A{i} A{0} A{0}\n", i - 1);
        }
        assert!(pp(&(s + "A59")).contains("宏展开得太多"));
    }
}
