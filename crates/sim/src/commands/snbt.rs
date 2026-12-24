//! NBT 的文字格式，照抄原版 26.3 `net/minecraft/nbt/SnbtGrammar`、`SnbtOperations`、`TagParser`（design.md D1）。
//! 改动：手写的递归下降，不用通用的文法机；一处写错时只报最先遇到的那个错，原版会把同一位置的几种错并在一起。
//! `\N{名字}` 只认几个常用的字（没有 Unicode 名字表）。

use super::nbt::{Compound, MAX_DEPTH, Tag};
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;

type Res<T> = Result<T, CommandError>;

/// 读一个值（`TagParser.parseAsArgument`），读完停在它后面。
pub(crate) fn read_tag(r: &mut Reader) -> Res<Tag> {
    literal(r, 0)
}

/// 读一个复合标签（`TagParser.parseCompoundAsArgument`）。
pub(crate) fn read_compound(r: &mut Reader) -> Res<Compound> {
    match read_tag(r)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(r.error("argument.nbt.expected.compound", &[])),
    }
}

/// 整串是一个值（`TagParser.parseFully`）。
pub fn parse(s: &str) -> Result<Tag, CommandError> {
    let text: Vec<char> = s.chars().collect();
    let mut r = Reader { text: &text, cursor: 0 };
    let t = read_tag(&mut r)?;
    r.skip_whitespace();
    if r.can_read(1) {
        return Err(r.error("argument.nbt.trailing", &[]));
    }
    Ok(t)
}


fn literal(r: &mut Reader, depth: usize) -> Res<Tag> {
    if depth >= MAX_DEPTH {
        return Err(r.error("arguments.nbtpath.too_deep", &[]));
    }
    r.skip_whitespace();
    match r.peek() {
        Some(c) if c.is_ascii_digit() || matches!(c, '+' | '-' | '.') => number(r),
        Some('"' | '\'') => quoted(r).map(Tag::String),
        Some('{') => map(r, depth),
        Some('[') => list(r, depth),
        _ => word(r, depth),
    }
}

/// `unquoted_string_or_builtin`
fn word(r: &mut Reader, depth: usize) -> Res<Tag> {
    let start = r.cursor;
    let s = unquoted(r)?;
    if r.peek() == Some('(') {
        r.cursor += 1;
        let mut args = Vec::new();
        items(r, ')', |r| {
            args.push(literal(r, depth + 1)?);
            Ok(())
        })?;
        return match (s.as_str(), args.as_slice()) {
            ("bool", [t]) => t.as_f64().map(|v| Tag::Byte((v != 0.0) as i8)).ok_or_else(|| r.error_at(start, "snbt.parser.expected_number_or_boolean", &[])),
            ("uuid", [t]) => t.as_str().and_then(uuid).map(Tag::IntArray).ok_or_else(|| r.error_at(start, "snbt.parser.expected_string_uuid", &[])),
            _ => Err(r.error_at(start, "snbt.parser.no_such_operation", &[&format!("{s}/{}", args.len())])),
        };
    }
    Ok(if s.eq_ignore_ascii_case("true") {
        Tag::Byte(1)
    } else if s.eq_ignore_ascii_case("false") {
        Tag::Byte(0)
    } else {
        Tag::String(s)
    })
}

/// `UUID.fromString`：五段十六进制 → 四个 int（`UUIDUtil.uuidToIntArray`）。
pub(crate) fn uuid(s: &str) -> Option<Vec<i32>> {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 5 || parts.iter().any(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_hexdigit())) {
        return None;
    }
    let mut v: u128 = 0;
    for (p, bits) in parts.iter().zip([32u32, 16, 16, 16, 48]) {
        let n = u64::from_str_radix(p, 16).ok()? & ((1u64 << bits) - 1);
        v = v << bits | n as u128;
    }
    Some([96, 64, 32, 0].iter().map(|s| (v >> s) as u32 as i32).collect())
}

fn unquoted(r: &mut Reader) -> Res<String> {
    let s = r.read_unquoted();
    if s.is_empty() { Err(r.error("snbt.parser.expected_unquoted_string", &[])) } else { Ok(s) }
}

/// 逗号隔开、允许末尾多一个逗号的一串，读到 `end` 为止。
fn items(r: &mut Reader, end: char, mut one: impl FnMut(&mut Reader) -> Res<()>) -> Res<()> {
    loop {
        r.skip_whitespace();
        if r.peek() == Some(end) {
            r.cursor += 1;
            return Ok(());
        }
        one(r)?;
        r.skip_whitespace();
        match r.peek() {
            Some(',') => r.cursor += 1,
            Some(c) if c == end => {}
            _ => return Err(r.error("parsing.expected", &[&end.to_string()])),
        }
    }
}

fn map(r: &mut Reader, depth: usize) -> Res<Tag> {
    r.cursor += 1;
    let mut out = Compound::new();
    items(r, '}', |r| {
        let start = r.cursor;
        let key = if matches!(r.peek(), Some('"' | '\'')) { quoted(r)? } else { unquoted(r)? };
        if key.is_empty() {
            return Err(r.error_at(start, "snbt.parser.empty_key", &[]));
        }
        r.skip_whitespace();
        r.expect(':')?;
        out.insert(key, literal(r, depth + 1)?);
        Ok(())
    })?;
    Ok(Tag::Compound(out))
}

fn list(r: &mut Reader, depth: usize) -> Res<Tag> {
    r.cursor += 1;
    r.skip_whitespace();
    let start = r.cursor;
    if let Some(k @ ('B' | 'I' | 'L')) = r.peek() {
        r.cursor += 1;
        r.skip_whitespace();
        if r.peek() == Some(';') {
            r.cursor += 1;
            return array(r, k);
        }
        r.cursor = start;
    }
    let mut out = Vec::new();
    items(r, ']', |r| {
        out.push(literal(r, depth + 1)?);
        Ok(())
    })?;
    Ok(Tag::List(out))
}

fn array(r: &mut Reader, kind: char) -> Res<Tag> {
    let mut v: Vec<i64> = Vec::new();
    items(r, ']', |r| {
        let start = r.cursor;
        let lit = integer(r)?;
        let ok = match (kind, lit.kind) {
            (_, None) => true,
            ('B', Some(k)) => k == 'b',
            ('I', Some(k)) => k != 'l',
            _ => true,
        };
        if !ok {
            return Err(r.error_at(start, "snbt.parser.invalid_array_element_type", &[]));
        }
        let default = match kind {
            'B' => 'b',
            'I' => 'i',
            _ => 'l',
        };
        v.push(lit.value(r, start, lit.kind.unwrap_or(default))?);
        Ok(())
    })?;
    Ok(match kind {
        'B' => Tag::ByteArray(v.into_iter().map(|x| x as i8).collect()),
        'I' => Tag::IntArray(v.into_iter().map(|x| x as i32).collect()),
        _ => Tag::LongArray(v),
    })
}

/// 一串数字，中间可以有下划线（`NumberRunParseRule`）。
fn digits(r: &mut Reader, radix: u32, expected: &'static str) -> Res<String> {
    let start = r.cursor;
    let mut raw = String::new();
    while let Some(c) = r.peek().filter(|c| *c == '_' || c.is_digit(radix)) {
        raw.push(c);
        r.cursor += 1;
    }
    if raw.is_empty() {
        return Err(r.error(expected, &[]));
    }
    if raw.starts_with('_') || raw.ends_with('_') {
        return Err(r.error_at(start, "snbt.parser.underscore_not_allowed", &[]));
    }
    raw.retain(|c| c != '_');
    Ok(raw)
}

struct IntLit {
    neg: bool,
    radix: u32,
    digits: String,
    /// 写明有没有符号（`u`、`s` 前缀）。
    signed: Option<bool>,
    /// b s i l
    kind: Option<char>,
}

impl IntLit {
    fn value(&self, r: &Reader, start: usize, kind: char) -> Res<i64> {
        let signed = self.signed.unwrap_or(self.radix == 10);
        if !signed && self.neg {
            return Err(r.error_at(start, "snbt.parser.expected_non_negative_number", &[]));
        }
        let bits = match kind {
            'b' => 8,
            's' => 16,
            'i' => 32,
            _ => 64,
        };
        let bad = || r.error_at(start, "snbt.parser.number_parse_failure", &[&format!("For input string: \"{}\"", self.digits)]);
        let n = u128::from_str_radix(&self.digits, self.radix).map_err(|_| bad())?;
        if signed {
            let lim = 1u128 << (bits - 1);
            if n > lim || n == lim && !self.neg {
                return Err(bad());
            }
            return Ok(if self.neg { (n as i128).wrapping_neg() as i64 } else { n as i64 });
        }
        if n >> bits != 0 {
            return Err(bad());
        }
        Ok(match kind {
            'b' => n as u8 as i8 as i64,
            's' => n as u16 as i16 as i64,
            'i' => n as u32 as i32 as i64,
            _ => n as u64 as i64,
        })
    }
}

fn sign(r: &mut Reader) -> bool {
    match r.peek() {
        Some(c @ ('+' | '-')) => {
            r.cursor += 1;
            c == '-'
        }
        _ => false,
    }
}

fn integer(r: &mut Reader) -> Res<IntLit> {
    const DEC: &str = "snbt.parser.expected_decimal_numeral";
    let neg = sign(r);
    let (mut radix, start) = (10, r.cursor);
    let digits = if r.peek() == Some('0') {
        r.cursor += 1;
        match r.peek() {
            Some('x' | 'X') => {
                r.cursor += 1;
                radix = 16;
                digits(r, 16, "snbt.parser.expected_hex_numeral")?
            }
            // `0b` 后面不是二进制数字时是"0，字节"
            Some('b' | 'B') if matches!(r.text.get(r.cursor + 1), Some('0' | '1')) => {
                r.cursor += 1;
                radix = 2;
                digits(r, 2, "snbt.parser.expected_binary_numeral")?
            }
            Some(c) if c.is_ascii_digit() || c == '_' => return Err(r.error_at(start, "snbt.parser.leading_zero_not_allowed", &[])),
            _ => "0".into(),
        }
    } else {
        digits(r, 10, DEC)?
    };
    let at = |r: &Reader, i: usize| r.text.get(r.cursor + i).map(|c| c.to_ascii_lowercase());
    let kind = |c: Option<char>| c.filter(|c| matches!(c, 'b' | 's' | 'i' | 'l'));
    let mut lit = IntLit { neg, radix, digits, signed: None, kind: None };
    if let (Some(p @ ('u' | 's')), Some(k)) = (at(r, 0), kind(at(r, 1))) {
        (lit.signed, lit.kind) = (Some(p == 's'), Some(k));
        r.cursor += 2;
    } else if let Some(k) = kind(at(r, 0)) {
        lit.kind = Some(k);
        r.cursor += 1;
    }
    Ok(lit)
}

/// 小数：有小数点、有指数、或者带 f、d 后缀的才算（`float_literal`）；不是时退回原处返回 None。
fn float(r: &mut Reader) -> Res<Option<Tag>> {
    const DEC: &str = "snbt.parser.expected_decimal_numeral";
    let start = r.cursor;
    let mut text = String::new();
    if sign(r) {
        text.push('-');
    }
    let mut sure = false;
    if r.peek() != Some('.') {
        match digits(r, 10, DEC) {
            Ok(d) => text.push_str(&d),
            Err(_) => {
                r.cursor = start;
                return Ok(None);
            }
        }
        if r.peek() == Some('.') {
            sure = true;
            r.cursor += 1;
            if r.peek().is_some_and(|c| c.is_ascii_digit()) {
                text.push('.');
                text.push_str(&digits(r, 10, DEC)?);
            }
        }
    } else {
        sure = true;
        r.cursor += 1;
        text.push_str("0.");
        text.push_str(&digits(r, 10, DEC)?);
    }
    if matches!(r.peek(), Some('e' | 'E')) {
        let back = r.cursor;
        r.cursor += 1;
        let neg = sign(r);
        match digits(r, 10, DEC) {
            Ok(d) => {
                text.push('e');
                text.push_str(if neg { "-" } else { "" });
                text.push_str(&d);
                sure = true;
            }
            Err(_) => r.cursor = back,
        }
    }
    let single = match r.peek() {
        Some(c @ ('f' | 'F' | 'd' | 'D')) => {
            r.cursor += 1;
            sure = true;
            c.eq_ignore_ascii_case(&'f')
        }
        _ => false,
    };
    if !sure {
        r.cursor = start;
        return Ok(None);
    }
    let bad = |r: &Reader| r.error_at(start, "snbt.parser.number_parse_failure", &[&format!("For input string: \"{text}\"")]);
    let inf = |r: &Reader| r.error_at(start, "snbt.parser.infinity_not_allowed", &[]);
    Ok(Some(if single {
        let v: f32 = text.parse().map_err(|_| bad(r))?;
        if !v.is_finite() {
            return Err(inf(r));
        }
        Tag::Float(v)
    } else {
        let v: f64 = text.parse().map_err(|_| bad(r))?;
        if !v.is_finite() {
            return Err(inf(r));
        }
        Tag::Double(v)
    }))
}

fn number(r: &mut Reader) -> Res<Tag> {
    if let Some(t) = float(r)? {
        return Ok(t);
    }
    let start = r.cursor;
    let lit = integer(r)?;
    let kind = lit.kind.unwrap_or('i');
    let v = lit.value(r, start, kind)?;
    Ok(match kind {
        'b' => Tag::Byte(v as i8),
        's' => Tag::Short(v as i16),
        'i' => Tag::Int(v as i32),
        _ => Tag::Long(v),
    })
}

fn quoted(r: &mut Reader) -> Res<String> {
    let q = r.peek().unwrap_or('"');
    r.cursor += 1;
    let mut out = String::new();
    while let Some(c) = r.peek() {
        r.cursor += 1;
        match c {
            c if c == q => return Ok(out),
            '\\' => out.push(escape(r)?),
            c => out.push(c),
        }
    }
    Err(r.error("snbt.parser.invalid_string_contents", &[]))
}

fn escape(r: &mut Reader) -> Res<char> {
    let start = r.cursor;
    let Some(c) = r.peek() else { return Err(r.error("snbt.parser.invalid_string_contents", &[])) };
    r.cursor += 1;
    let hex = |r: &mut Reader, n: usize| -> Res<char> {
        let s: String = r.text[r.cursor..].iter().take(n).take_while(|c| c.is_ascii_hexdigit()).collect();
        if s.len() != n {
            return Err(r.error("snbt.parser.expected_hex_escape", &[&n.to_string()]));
        }
        r.cursor += n;
        let v = u32::from_str_radix(&s, 16).unwrap_or(u32::MAX);
        char::from_u32(v).ok_or_else(|| r.error_at(start, "snbt.parser.invalid_codepoint", &[&format!("U+{v:08X}")]))
    };
    Ok(match c {
        'b' => '\u{8}',
        's' => ' ',
        't' => '\t',
        'n' => '\n',
        'f' => '\u{c}',
        'r' => '\r',
        '\\' | '\'' | '"' => c,
        'x' => hex(r, 2)?,
        'u' => hex(r, 4)?,
        'U' => hex(r, 8)?,
        'N' => {
            r.expect('{')?;
            let mut name = String::new();
            while let Some(c) = r.peek().filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-')) {
                name.push(c);
                r.cursor += 1;
            }
            r.expect('}')?;
            match name.to_ascii_uppercase().as_str() {
                "SPACE" => ' ',
                "NO-BREAK SPACE" => '\u{a0}',
                "SNOWMAN" => '\u{2603}',
                "BULLET" => '\u{2022}',
                _ => return Err(r.error_at(start, "snbt.parser.invalid_character_name", &[])),
            }
        }
        _ => return Err(r.error_at(start, "snbt.parser.invalid_string_contents", &[])),
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    fn ok(s: &str) -> String {
        parse(s).unwrap_or_else(|e| panic!("{s}：{e:?}")).to_string()
    }

    fn key(s: &str) -> String {
        parse(s).expect_err(s).key().unwrap_or_default().to_string()
    }

    #[test]
    fn numbers() {
        assert_eq!(ok("[1b,2S,3,4L,5.5f,6.0,7d,.5,8.,1e3,-1.5E-7]"), "[1b,2s,3,4L,5.5f,6.0d,7.0d,0.5d,8.0d,1000.0d,-1.5E-7d]");
        assert_eq!(ok("[0xFF,0xFFub,0b101,0b,1_000,255ub,-128sb,0xffffffff]"), "[255,-1b,5,0b,1000,-1b,-128b,-1]");
        assert_eq!(ok("[1e10,1.0e10f,123456789.0]"), "[1.0E10d,1.0E10f,1.23456789E8d]");
        assert_eq!(key("007"), "snbt.parser.leading_zero_not_allowed");
        assert_eq!(key("300b"), "snbt.parser.number_parse_failure");
        assert_eq!(key("-1ub"), "snbt.parser.expected_non_negative_number");
        assert_eq!(key("1e999"), "snbt.parser.infinity_not_allowed");
    }

    #[test]
    fn strings_and_builtins() {
        assert_eq!(ok(r#"['a"b',"c'd",'e"\'','\x41\u00e9\n',plain_1.x,true,FALSE]"#), "['a\"b',\"c'd\",'e\"\\'',\"Aé\\n\",\"plain_1.x\",1b,0b]");
        assert_eq!(ok("bool(2)"), "1b");
        assert_eq!(ok(r#"uuid("00000001-0002-0003-0004-000000000005")"#), "[I;1,131075,262144,5]");
        assert_eq!(key("nope(1)"), "snbt.parser.no_such_operation");
        assert_eq!(key("\"abc"), "snbt.parser.invalid_string_contents");
    }

    #[test]
    fn containers() {
        assert_eq!(ok("{ b : 1 , 'a c':[ 1 , 'x' , ] , }"), r#"{"a c":[1,"x"],b:1}"#);
        assert_eq!(ok("[I;1,2b,3]"), "[I;1,2,3]");
        assert_eq!(ok("[L;]"), "[L;]");
        assert_eq!(ok("[B, I]"), r#"["B","I"]"#);
        assert_eq!(key("[B;1,2s]"), "snbt.parser.invalid_array_element_type");
        assert_eq!(key("{'':1}"), "snbt.parser.empty_key");
        assert_eq!(key("{} x"), "argument.nbt.trailing");
        // 套得太深时报错，不把栈用完
        assert_eq!(key(&"[".repeat(100_000)), "arguments.nbtpath.too_deep");
    }
}
