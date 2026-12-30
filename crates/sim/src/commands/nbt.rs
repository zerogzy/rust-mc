//! NBT 值，照抄原版 26.3 `net/minecraft/nbt`：`Tag` 的各子类、`NbtUtils.compareNbt`、`StringTagVisitor`
//! （openspec 变更 vanilla-commands，design.md D1）。

use std::collections::BTreeMap;
use std::fmt::{self, Write};

/// `CompoundTag`。按键排序，写成文字时次序固定（`StringTagVisitor` 也排序）。
pub type Compound = BTreeMap<String, Tag>;

/// 一个 NBT 值（`Tag`）。
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    ByteArray(Vec<i8>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
    List(Vec<Tag>),
    Compound(Compound),
}

impl Tag {
    pub fn compound() -> Self {
        Tag::Compound(Compound::new())
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }

    /// 数字的值（`NumericTag.doubleValue`）；不是数字是 None。
    pub fn as_f64(&self) -> Option<f64> {
        Some(match *self {
            Tag::Byte(v) => v as f64,
            Tag::Short(v) => v as f64,
            Tag::Int(v) => v as f64,
            Tag::Long(v) => v as f64,
            Tag::Float(v) => v as f64,
            Tag::Double(v) => v,
            _ => return None,
        })
    }

    /// 类型名（`TagType.getName`）。
    pub fn type_name(&self) -> &'static str {
        match self {
            Tag::Byte(_) => "BYTE",
            Tag::Short(_) => "SHORT",
            Tag::Int(_) => "INT",
            Tag::Long(_) => "LONG",
            Tag::Float(_) => "FLOAT",
            Tag::Double(_) => "DOUBLE",
            Tag::String(_) => "STRING",
            Tag::ByteArray(_) => "BYTE[]",
            Tag::IntArray(_) => "INT[]",
            Tag::LongArray(_) => "LONG[]",
            Tag::List(_) => "LIST",
            Tag::Compound(_) => "COMPOUND",
        }
    }

    /// 列表和三种数组的长度（`CollectionTag.size`）；别的是 None。
    pub fn collection_len(&self) -> Option<usize> {
        match self {
            Tag::List(l) => Some(l.len()),
            Tag::ByteArray(l) => Some(l.len()),
            Tag::IntArray(l) => Some(l.len()),
            Tag::LongArray(l) => Some(l.len()),
            _ => None,
        }
    }

    /// 列表、数组的第几个（数组里的包成数字）。
    pub fn element(&self, i: usize) -> Option<Tag> {
        match self {
            Tag::List(l) => l.get(i).cloned(),
            Tag::ByteArray(l) => l.get(i).map(|v| Tag::Byte(*v)),
            Tag::IntArray(l) => l.get(i).map(|v| Tag::Int(*v)),
            Tag::LongArray(l) => l.get(i).map(|v| Tag::Long(*v)),
            _ => None,
        }
    }

    /// `CollectionTag.addTag`：数组只收数字，列表什么都收。位置越界返回 Err。
    pub fn insert_element(&mut self, i: usize, v: Tag) -> Result<bool, ()> {
        let n = self.collection_len().ok_or(())?;
        if i > n {
            return Err(());
        }
        let num = v.as_f64();
        Ok(match (self, num) {
            (Tag::List(l), _) => {
                l.insert(i, v);
                true
            }
            (Tag::ByteArray(l), Some(_)) => {
                l.insert(i, v.as_i64() as i8);
                true
            }
            (Tag::IntArray(l), Some(_)) => {
                l.insert(i, v.as_i64() as i32);
                true
            }
            (Tag::LongArray(l), Some(_)) => {
                l.insert(i, v.as_i64());
                true
            }
            _ => false,
        })
    }

    /// `CollectionTag.setTag`。
    pub fn set_element(&mut self, i: usize, v: Tag) -> bool {
        if self.collection_len().is_none_or(|n| i >= n) {
            return false;
        }
        match self {
            Tag::List(l) => l[i] = v,
            _ if v.as_f64().is_none() => return false,
            Tag::ByteArray(l) => l[i] = v.as_i64() as i8,
            Tag::IntArray(l) => l[i] = v.as_i64() as i32,
            Tag::LongArray(l) => l[i] = v.as_i64(),
            _ => return false,
        }
        true
    }

    pub fn remove_element(&mut self, i: usize) {
        match self {
            Tag::List(l) => drop(l.remove(i)),
            Tag::ByteArray(l) => drop(l.remove(i)),
            Tag::IntArray(l) => drop(l.remove(i)),
            Tag::LongArray(l) => drop(l.remove(i)),
            _ => {}
        }
    }

    pub fn clear_elements(&mut self) {
        match self {
            Tag::List(l) => l.clear(),
            Tag::ByteArray(l) => l.clear(),
            Tag::IntArray(l) => l.clear(),
            Tag::LongArray(l) => l.clear(),
            _ => {}
        }
    }

    /// `NumericTag.longValue`：小数向下取整（`Mth.floor`），不是数字是 0。
    pub fn as_i64(&self) -> i64 {
        match *self {
            Tag::Byte(v) => v as i64,
            Tag::Short(v) => v as i64,
            Tag::Int(v) => v as i64,
            Tag::Long(v) => v,
            Tag::Float(v) => v.floor() as i64,
            Tag::Double(v) => v.floor() as i64,
            _ => 0,
        }
    }

    /// `ValueInput.getBooleanOr` 的读法：`NumericTag.byteValue` 不是 0，所以 `0.5`、`256` 是假；不是数字是 None。
    /// `Codec.BOOL` 读的键是另一条（`NbtOps.getBooleanValue`）：不等于 0 就是真。
    pub fn as_bool(&self) -> Option<bool> {
        let byte = match *self {
            // `Mth.floor` 先收到 int 的范围里
            Tag::Float(v) => v.floor() as i32 as i8,
            Tag::Double(v) => v.floor() as i32 as i8,
            _ => self.as_f64().map(|_| self.as_i64() as i8)?,
        };
        Some(byte != 0)
    }

    /// `NbtUtils.compareNbt(pattern, tag, partialListMatches = true)`：`self` 是要求。
    pub fn matches(&self, tag: Option<&Tag>) -> bool {
        let Some(tag) = tag else { return false };
        match (self, tag) {
            (Tag::Compound(want), Tag::Compound(have)) => have.len() >= want.len() && want.iter().all(|(k, v)| v.matches(have.get(k))),
            (Tag::List(want), Tag::List(have)) => {
                if want.is_empty() {
                    return have.is_empty();
                }
                have.len() >= want.len() && want.iter().all(|w| have.iter().any(|h| w.matches(Some(h))))
            }
            _ => self == tag,
        }
    }

    /// 套了多少层（`NbtPath.isTooDeep`）：从 `depth` 层算起到没到 512。
    pub fn too_deep(&self, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        match self {
            Tag::Compound(c) => c.values().any(|t| t.too_deep(depth + 1)),
            Tag::List(l) => l.iter().any(|t| t.too_deep(depth + 1)),
            _ => false,
        }
    }
}

/// `Tag.MAX_DEPTH`
pub const MAX_DEPTH: usize = 512;

/// `CompoundTag.merge`：复合标签逐层并，别的盖掉。
pub fn merge(into: &mut Compound, from: &Compound) {
    for (k, v) in from {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => drop(into.insert(k.clone(), v.clone())),
        }
    }
}

/// Java 的 `Double.toString`、`Float.toString`：10⁻³～10⁷ 之外用科学计数。
pub(super) fn java_float(v: impl Into<f64> + fmt::Debug + fmt::UpperExp + Copy) -> String {
    let a: f64 = v.into().abs();
    if a == 0.0 || (1e-3..1e7).contains(&a) {
        return format!("{v:?}");
    }
    let s = format!("{v:E}");
    match s.split_once('E') {
        Some((m, e)) if !m.contains('.') => format!("{m}.0E{e}"),
        _ => s,
    }
}

/// Java 的 `String.format("%.<n>f", v)`：在最短的十进制写法上四舍五入（Rust 的 `{:.n}` 正好一半时取偶数）。
pub(super) fn java_fixed(v: f64, n: usize) -> String {
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let s = v.to_string();
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    if frac.len() <= n {
        return format!("{v:.n$}");
    }
    let up = frac.as_bytes()[n] >= b'5';
    let mut d: Vec<u8> = int.bytes().chain(frac.bytes().take(n)).collect();
    if up {
        let mut i = d.len();
        loop {
            if i == 0 || d[i - 1] == b'-' {
                d.insert(i, b'1');
                break;
            }
            i -= 1;
            if d[i] != b'9' {
                d[i] += 1;
                break;
            }
            d[i] = b'0';
        }
    }
    if n > 0 {
        d.insert(d.len() - n, b'.');
    }
    d.into_iter().map(char::from).collect()
}

#[cfg(test)]
mod fixed_tests {
    use super::java_fixed;

    #[test]
    fn rounds_half_up() {
        for (v, n, want) in [(2.25, 1, "2.3"), (100.5, 0, "101"), (9.995, 2, "10.00"), (-0.125, 2, "-0.13"), (-9.95, 1, "-10.0"), (3.0, 2, "3.00"), (1.004, 2, "1.00"), (f64::MAX * 2.0, 2, "Infinity")] {
            assert_eq!(java_fixed(v, n), want, "{v}");
        }
    }
}

/// `StringTag.quoteAndEscape`：里面先出现哪种引号，外面就用另一种。
pub fn quote(s: &str) -> String {
    let q = match s.chars().find(|c| matches!(c, '"' | '\'')) {
        Some('"') => '\'',
        _ => '"',
    };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => drop(write!(out, "\\x{:02x}", c as u32)),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// `StringTagVisitor.UNQUOTED_KEY_MATCH`
fn plain_key(k: &str) -> bool {
    let mut it = k.chars();
    !k.eq_ignore_ascii_case("true")
        && !k.eq_ignore_ascii_case("false")
        && it.next().is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '.' | '_'))
        && it.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

fn join<T>(f: &mut fmt::Formatter<'_>, open: &str, list: &[T], mut one: impl FnMut(&mut fmt::Formatter<'_>, &T) -> fmt::Result) -> fmt::Result {
    f.write_str(open)?;
    for (i, x) in list.iter().enumerate() {
        if i > 0 {
            f.write_char(',')?;
        }
        one(f, x)?;
    }
    f.write_char(']')
}

/// SNBT 文字（`Tag.toString`）。
impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Tag::Byte(v) => write!(f, "{v}b"),
            Tag::Short(v) => write!(f, "{v}s"),
            Tag::Int(v) => write!(f, "{v}"),
            Tag::Long(v) => write!(f, "{v}L"),
            Tag::Float(v) => write!(f, "{}f", java_float(*v)),
            Tag::Double(v) => write!(f, "{}d", java_float(*v)),
            Tag::String(s) => f.write_str(&quote(s)),
            Tag::ByteArray(l) => join(f, "[B;", l, |f, v| write!(f, "{v}B")),
            Tag::IntArray(l) => join(f, "[I;", l, |f, v| write!(f, "{v}")),
            Tag::LongArray(l) => join(f, "[L;", l, |f, v| write!(f, "{v}L")),
            Tag::List(l) => join(f, "[", l, |f, v| write!(f, "{v}")),
            Tag::Compound(c) => {
                f.write_char('{')?;
                for (i, (k, v)) in c.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    if plain_key(k) {
                        f.write_str(k)?;
                    } else {
                        f.write_str(&quote(k))?;
                    }
                    write!(f, ":{v}")?;
                }
                f.write_char('}')
            }
        }
    }
}

impl Tag {
    /// 反馈里的写法（`NbtUtils.toPrettyComponent`，即不缩进的 `TextComponentTagVisitor`）：元素之间是 `, `，键后面是 `: `。
    /// 原版的键按存的次序，这里按字母序。
    pub fn pretty(&self) -> String {
        fn list<T>(open: &str, l: &[T], one: impl Fn(&T) -> String) -> String {
            // 数组的类型后面先有一个空格：`[I; 1, 2]`
            let sep = if open.len() > 1 && !l.is_empty() { " " } else { "" };
            format!("{open}{sep}{}]", l.iter().map(one).collect::<Vec<_>>().join(", "))
        }
        match self {
            Tag::ByteArray(l) => list("[B;", l, |v| format!("{v}b")),
            Tag::IntArray(l) => list("[I;", l, |v| v.to_string()),
            Tag::LongArray(l) => list("[L;", l, |v| format!("{v}L")),
            Tag::List(l) => list("[", l, Tag::pretty),
            Tag::Compound(c) => {
                // SIMPLE_VALUE = [A-Za-z0-9._+-]+
                let key = |k: &str| {
                    let simple = !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'));
                    if simple { k.to_string() } else { quote(k) }
                };
                format!("{{{}}}", c.iter().map(|(k, v)| format!("{}: {}", key(k), v.pretty())).collect::<Vec<_>>().join(", "))
            }
            t => t.to_string(),
        }
    }
}
