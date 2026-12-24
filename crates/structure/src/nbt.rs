//! 读 NBT（`NbtIo`）。文件来自玩家放的数据包，长度字段一律不信：先和剩下的字节比，再分配。

use std::collections::BTreeMap;
use std::io::Read;

#[derive(Clone, PartialEq, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

pub type Compound = BTreeMap<String, Tag>;

/// 解压后最多这么大。官方和 Katter's 的模板都不到 6 MB。
const MAX_RAW: u64 = 64 << 20;
/// 原版 `NbtAccounter` 的最大嵌套层数。
const MAX_DEPTH: u32 = 512;

impl Tag {
    /// 各种数字类型都当 int 读（`NumericTag.intValue`）；浮点向下取整，超界饱和。
    pub fn as_int(&self) -> Option<i32> {
        Some(match self {
            Tag::Byte(v) => *v as i32,
            Tag::Short(v) => *v as i32,
            Tag::Int(v) => *v,
            Tag::Long(v) => *v as i32,
            Tag::Float(v) => v.floor() as i32,
            Tag::Double(v) => v.floor() as i32,
            _ => return None,
        })
    }
    pub fn as_double(&self) -> Option<f64> {
        Some(match self {
            Tag::Byte(v) => *v as f64,
            Tag::Short(v) => *v as f64,
            Tag::Int(v) => *v as f64,
            Tag::Long(v) => *v as f64,
            Tag::Float(v) => *v as f64,
            Tag::Double(v) => *v,
            _ => return None,
        })
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_list(&self) -> Option<&[Tag]> {
        match self {
            Tag::List(l) => Some(l),
            _ => None,
        }
    }
    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }
}

/// gzip 压缩的 NBT，根必须是 compound。
pub fn read_compressed(gzip: &[u8]) -> Result<Compound, String> {
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(gzip).take(MAX_RAW + 1).read_to_end(&mut raw).map_err(|e| format!("解压失败：{e}"))?;
    if raw.len() as u64 > MAX_RAW {
        return Err(format!("解压后超过 {} MB", MAX_RAW >> 20));
    }
    read(&raw)
}

/// 没压缩的 NBT，根必须是 compound。
pub fn read(raw: &[u8]) -> Result<Compound, String> {
    let mut r = Reader { raw, at: 0 };
    if r.u8()? != 10 {
        return Err("根不是 compound".into());
    }
    r.string()?;
    r.compound(0)
}

struct Reader<'a> {
    raw: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.at.checked_add(n).filter(|e| *e <= self.raw.len());
        let end = end.ok_or_else(|| format!("数据在第 {} 字节处断了", self.at))?;
        let s = &self.raw[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().unwrap())
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.array::<1>()?[0])
    }
    fn len(&mut self) -> Result<usize, String> {
        let n = i32::from_be_bytes(self.array()?);
        usize::try_from(n).map_err(|_| format!("长度是负数：{n}"))
    }
    /// 一段 n 个、每个 N 字节的数组。
    fn items<const N: usize>(&mut self) -> Result<impl Iterator<Item = [u8; N]> + use<'a, N>, String> {
        let n = self.len()?;
        let bytes = self.take(n.checked_mul(N).ok_or("长度太大")?)?;
        Ok(bytes.chunks_exact(N).map(|c| c.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, String> {
        let n = u16::from_be_bytes(self.array()?) as usize;
        let bytes = self.take(n)?;
        match std::str::from_utf8(bytes) {
            // Java 的“改过的 UTF-8”只有 0 和四字节以外的字符两处不同，都不是合法的 UTF-8 或者不会出现
            Ok(s) if !bytes.iter().any(|b| *b >= 0xF0) => Ok(s.to_string()),
            _ => modified_utf8(bytes),
        }
    }
    fn tag(&mut self, kind: u8, depth: u32) -> Result<Tag, String> {
        Ok(match kind {
            1 => Tag::Byte(self.u8()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(i32::from_be_bytes(self.array()?)),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Float(f32::from_be_bytes(self.array()?)),
            6 => Tag::Double(f64::from_be_bytes(self.array()?)),
            7 => Tag::ByteArray(self.items::<1>()?.map(|b| b[0] as i8).collect()),
            8 => Tag::String(self.string()?),
            9 => {
                if depth >= MAX_DEPTH {
                    return Err(format!("嵌套超过 {MAX_DEPTH} 层"));
                }
                let kind = self.u8()?;
                let n = self.len()?;
                if kind == 0 && n > 0 {
                    return Err("列表没写元素类型".into());
                }
                // 每个元素至少一个字节
                if n > self.raw.len() - self.at {
                    return Err(format!("列表声称有 {n} 个元素，数据不够"));
                }
                let mut list = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    list.push(unwrap(self.tag(kind, depth + 1)?));
                }
                Tag::List(list)
            }
            10 => Tag::Compound(self.compound(depth)?),
            11 => Tag::IntArray(self.items::<4>()?.map(i32::from_be_bytes).collect()),
            12 => Tag::LongArray(self.items::<8>()?.map(i64::from_be_bytes).collect()),
            other => return Err(format!("不认识的类型 {other}")),
        })
    }
    fn compound(&mut self, depth: u32) -> Result<Compound, String> {
        if depth >= MAX_DEPTH {
            return Err(format!("嵌套超过 {MAX_DEPTH} 层"));
        }
        let mut out = Compound::new();
        loop {
            let kind = self.u8()?;
            if kind == 0 {
                return Ok(out);
            }
            let name = self.string()?;
            let value = self.tag(kind, depth + 1)?;
            out.insert(name, value);
        }
    }
}

/// 元素类型不一的列表存成 `{"": 值}` 的列表，读的时候拆开（`ListTag.tryUnwrap`）。
fn unwrap(tag: Tag) -> Tag {
    match tag {
        Tag::Compound(mut c) if c.len() == 1 && c.contains_key("") => c.remove("").unwrap(),
        other => other,
    }
}

/// Java 的 `readUTF`：0 写成两字节，四字节的字符写成一对各三字节的代理。
fn modified_utf8(bytes: &[u8]) -> Result<String, String> {
    let bad = || "字符串不是合法的 UTF-8".to_string();
    let next = |i: usize| bytes.get(i).filter(|b| **b & 0xC0 == 0x80).map(|b| (*b & 0x3F) as u16).ok_or_else(bad);
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i] as u16;
        let (unit, n) = match b >> 4 {
            0..=7 => (b, 1),
            12 | 13 => ((b & 0x1F) << 6 | next(i + 1)?, 2),
            14 => ((b & 0x0F) << 12 | next(i + 1)? << 6 | next(i + 2)?, 3),
            _ => return Err(bad()),
        };
        units.push(unit);
        i += n;
    }
    Ok(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modified_utf8_strings() {
        assert_eq!(modified_utf8("石头 stone".as_bytes()).unwrap(), "石头 stone");
        assert_eq!(modified_utf8(&[0xC0, 0x80, b'a']).unwrap(), "\0a");
        // U+1F600 的代理对
        assert_eq!(modified_utf8(&[0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]).unwrap(), "\u{1F600}");
        assert!(modified_utf8(&[0xE0, 0x80]).is_err());
        assert!(modified_utf8(&[0xFF]).is_err());
    }

    #[test]
    fn mixed_lists_are_unwrapped() {
        // {"l": [{"": 1b}, {"": "a"}, {"x": 2b}]}
        let mut raw = vec![10, 0, 0, 9, 0, 1, b'l', 10, 0, 0, 0, 3];
        raw.extend([1, 0, 0, 1, 0]);
        raw.extend([8, 0, 0, 0, 1, b'a', 0]);
        raw.extend([1, 0, 1, b'x', 2, 0]);
        raw.push(0);
        let c = read(&raw).unwrap();
        let x = Compound::from([("x".to_string(), Tag::Byte(2))]);
        assert_eq!(c["l"], Tag::List(vec![Tag::Byte(1), Tag::String("a".into()), Tag::Compound(x)]));
    }
}
