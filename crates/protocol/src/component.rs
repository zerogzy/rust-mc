//! 给人看的文字：原文，或者翻译键加参数。只有断开原因和协商失败用得到的那部分 `Component`。

use std::borrow::Cow;
use std::fmt;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};

/// 参数最多嵌套几层。
const MAX_DEPTH: u32 = 16;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Component {
    Literal(String),
    Translatable { key: Cow<'static, str>, args: Vec<Component> },
    /// 几段接在一起，照 `MutableComponent.append`。至少一段。
    Compound(Vec<Component>),
    /// 有颜色的（`0xRRGGBB`），照 `MutableComponent.withColor`。样式里别的（粗体、点击事件）还没有。
    Styled { color: u32, text: Box<Component> },
}

impl Component {
    pub fn literal(s: impl Into<String>) -> Component {
        Component::Literal(s.into())
    }

    pub const fn translatable(key: &'static str) -> Component {
        Component::Translatable { key: Cow::Borrowed(key), args: Vec::new() }
    }

    /// 带参数的翻译键，参数是原文。
    pub fn translatable_with<A: Into<Component>>(key: &'static str, args: impl IntoIterator<Item = A>) -> Component {
        Component::Translatable { key: Cow::Borrowed(key), args: args.into_iter().map(Into::into).collect() }
    }

    /// 后面接一段，照 `MutableComponent.append`。
    pub fn append(self, next: impl Into<Component>) -> Component {
        let mut parts = match self {
            Component::Compound(parts) => parts,
            one => vec![one],
        };
        parts.push(next.into());
        Component::Compound(parts)
    }

    pub fn with_color(self, color: u32) -> Component {
        Component::Styled { color, text: Box::new(self) }
    }

    /// 最外面那层的颜色。
    pub fn color(&self) -> Option<u32> {
        if let Component::Styled { color, .. } = self { Some(*color) } else { None }
    }

    /// 各段；不是接起来的就只有自己。
    pub fn parts(&self) -> &[Component] {
        match self {
            Component::Compound(parts) => parts,
            one => std::slice::from_ref(one),
        }
    }

    /// 翻译键；原文没有。接起来的看第一段。
    pub fn key(&self) -> Option<&str> {
        match self {
            Component::Literal(_) => None,
            Component::Translatable { key, .. } => Some(key),
            Component::Compound(parts) => parts.first()?.key(),
            Component::Styled { text, .. } => text.key(),
        }
    }

    pub fn args(&self) -> &[Component] {
        match self {
            Component::Literal(_) => &[],
            Component::Translatable { args, .. } => args,
            Component::Compound(parts) => parts.first().map_or(&[], Component::args),
            Component::Styled { text, .. } => text.args(),
        }
    }

    pub(crate) fn encode(&self, out: &mut FriendlyByteBuf) -> Result<(), CodecError> {
        match self {
            Component::Literal(s) => {
                out.write_byte(0);
                out.write_utf(s)
            }
            Component::Translatable { key, args } => {
                out.write_byte(1);
                out.write_utf(key)?;
                out.write_count(args.len())?;
                args.iter().try_for_each(|a| a.encode(out))
            }
            Component::Compound(parts) => {
                if parts.is_empty() {
                    return Err(CodecError::new("接起来的文字一段也没有"));
                }
                out.write_byte(2);
                out.write_count(parts.len())?;
                parts.iter().try_for_each(|p| p.encode(out))
            }
            Component::Styled { color, text } => {
                out.write_byte(3);
                out.write_int(*color as i32);
                text.encode(out)
            }
        }
    }

    pub(crate) fn decode(input: &mut ByteReader) -> Result<Component, CodecError> {
        Self::decode_at(input, 0)
    }

    fn decode_at(input: &mut ByteReader, depth: u32) -> Result<Component, CodecError> {
        if depth >= MAX_DEPTH {
            return Err(CodecError::new("文字嵌套太深"));
        }
        let list = |input: &mut ByteReader| -> Result<Vec<Component>, CodecError> {
            let n = input.read_count()?;
            (0..n).map(|_| Self::decode_at(input, depth + 1)).collect()
        };
        match input.read_byte()? {
            0 => Ok(Component::Literal(input.read_utf()?)),
            1 => Ok(Component::Translatable { key: Cow::Owned(input.read_utf()?), args: list(input)? }),
            2 => match list(input)? {
                parts if parts.is_empty() => Err(CodecError::new("接起来的文字一段也没有")),
                parts => Ok(Component::Compound(parts)),
            },
            3 => Ok(Component::Styled { color: input.read_int()? as u32, text: Box::new(Self::decode_at(input, depth + 1)?) }),
            n => Err(CodecError(format!("没有第 {n} 种文字"))),
        }
    }
}

impl From<String> for Component {
    fn from(s: String) -> Component {
        Component::Literal(s)
    }
}

impl From<&str> for Component {
    fn from(s: &str) -> Component {
        Component::Literal(s.to_owned())
    }
}

/// 没有翻译表时的写法：`键[参数, 参数]`。
impl fmt::Display for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Component::Literal(s) => f.write_str(s),
            Component::Translatable { key, args } => {
                f.write_str(key)?;
                for (i, a) in args.iter().enumerate() {
                    write!(f, "{}{a}", if i == 0 { "[" } else { ", " })?;
                }
                if args.is_empty() { Ok(()) } else { f.write_str("]") }
            }
            Component::Compound(parts) => parts.iter().try_for_each(|p| write!(f, "{p}")),
            Component::Styled { text, .. } => write!(f, "{text}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_too_deep_is_an_error() {
        let mut c = Component::literal("x");
        for _ in 0..MAX_DEPTH - 1 {
            c = Component::translatable_with("k", [c]);
        }
        let encode = |c: &Component| {
            let mut out = FriendlyByteBuf::new();
            c.encode(&mut out).unwrap();
            out.into_vec()
        };
        assert_eq!(Component::decode(&mut ByteReader::new(&encode(&c))).unwrap(), c);
        let deeper = Component::translatable_with("k", [c]);
        assert!(Component::decode(&mut ByteReader::new(&encode(&deeper))).is_err());
    }

    #[test]
    fn color_round_trips_and_is_transparent() {
        let inner = Component::translatable_with("k", [Component::literal("x").with_color(0x55FF55)]);
        let c = inner.clone().with_color(0xFFAA00);
        assert_eq!((c.color(), inner.color(), c.key(), c.args().len()), (Some(0xFFAA00), None, Some("k"), 1));
        assert_eq!(c.to_string(), "k[x]");
        let mut out = FriendlyByteBuf::new();
        c.encode(&mut out).unwrap();
        let bytes = out.into_vec();
        assert_eq!(Component::decode(&mut ByteReader::new(&bytes)).unwrap(), c);
        for n in 0..bytes.len() {
            assert!(Component::decode(&mut ByteReader::new(&bytes[..n])).is_err(), "截到 {n} 字节");
        }
        // 颜色也算一层
        let deep = (0..MAX_DEPTH).fold(Component::literal("x"), |c, _| c.with_color(0));
        let mut out = FriendlyByteBuf::new();
        deep.encode(&mut out).unwrap();
        assert!(Component::decode(&mut ByteReader::new(&out.into_vec())).is_err());
    }

    #[test]
    fn display() {
        assert_eq!(Component::translatable("a.b").to_string(), "a.b");
        assert_eq!(Component::translatable_with("a", ["1", "2"]).to_string(), "a[1, 2]");
    }

    #[test]
    fn appended_parts_round_trip_and_keep_the_first_key() {
        let c = Component::translatable_with("a", ["1"]).append(Component::translatable("b")).append("c");
        assert_eq!((c.key(), c.args().len(), c.parts().len()), (Some("a"), 1, 3));
        assert_eq!(c.to_string(), "a[1]bc");
        let mut out = FriendlyByteBuf::new();
        c.encode(&mut out).unwrap();
        let bytes = out.into_vec();
        assert_eq!(Component::decode(&mut ByteReader::new(&bytes)).unwrap(), c);
        for n in 0..bytes.len() {
            assert!(Component::decode(&mut ByteReader::new(&bytes[..n])).is_err(), "截到 {n} 字节");
        }
        // 空的接不出来：两端都不认
        assert!(Component::Compound(vec![]).encode(&mut FriendlyByteBuf::new()).is_err());
        assert!(Component::decode(&mut ByteReader::new(&[2, 0])).is_err());
        assert!(Component::decode(&mut ByteReader::new(&[3, 0])).is_err());
    }
}
