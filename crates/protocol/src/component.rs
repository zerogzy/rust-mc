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

    /// 翻译键；原文没有。
    pub fn key(&self) -> Option<&str> {
        match self {
            Component::Literal(_) => None,
            Component::Translatable { key, .. } => Some(key),
        }
    }

    pub fn args(&self) -> &[Component] {
        match self {
            Component::Literal(_) => &[],
            Component::Translatable { args, .. } => args,
        }
    }

    pub(crate) fn encode(&self, out: &mut FriendlyByteBuf) -> Result<(), CodecError> {
        match self {
            Component::Literal(s) => {
                out.write_bool(false);
                out.write_utf(s)
            }
            Component::Translatable { key, args } => {
                out.write_bool(true);
                out.write_utf(key)?;
                out.write_count(args.len())?;
                args.iter().try_for_each(|a| a.encode(out))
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
        if !input.read_bool()? {
            return Ok(Component::Literal(input.read_utf()?));
        }
        let key = Cow::Owned(input.read_utf()?);
        let n = input.read_count()?;
        let args = (0..n).map(|_| Self::decode_at(input, depth + 1)).collect::<Result<_, _>>()?;
        Ok(Component::Translatable { key, args })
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
    fn display() {
        assert_eq!(Component::translatable("a.b").to_string(), "a.b");
        assert_eq!(Component::translatable_with("a", ["1", "2"]).to_string(), "a[1, 2]");
    }
}
