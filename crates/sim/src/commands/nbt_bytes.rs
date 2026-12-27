//! NBT 在网络上的字节（openspec 变更 net-display），照原版 26.3 `NbtIo.writeAnyTag`、`readAnyTag`：一个字节的类型，后面是内容，没有名字。
//! 和原版不同：文字用普通的 UTF-8，不是 Java 改过的那种；两端都是自己的程序。

use super::nbt::{Compound, Tag};

/// 嵌套最多多少层（`NbtAccounter.DEFAULT_MAX_DEPTH`）。
const MAX_DEPTH: usize = 512;
/// 混着放的列表，里面每一个包一层只有这个键的复合标签（`ListTag.wrapElement`）。
const WRAP: &str = "";

impl Tag {
    fn type_id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(_) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = vec![self.type_id()];
        self.payload(&mut o);
        o
    }

    fn payload(&self, o: &mut Vec<u8>) {
        match self {
            Tag::Byte(v) => o.push(*v as u8),
            Tag::Short(v) => o.extend(v.to_be_bytes()),
            Tag::Int(v) => o.extend(v.to_be_bytes()),
            Tag::Long(v) => o.extend(v.to_be_bytes()),
            Tag::Float(v) => o.extend(v.to_be_bytes()),
            Tag::Double(v) => o.extend(v.to_be_bytes()),
            Tag::String(s) => string(o, s),
            Tag::ByteArray(v) => {
                count(o, v.len());
                o.extend(v.iter().map(|b| *b as u8));
            }
            Tag::IntArray(v) => {
                count(o, v.len());
                v.iter().for_each(|x| o.extend(x.to_be_bytes()));
            }
            Tag::LongArray(v) => {
                count(o, v.len());
                v.iter().for_each(|x| o.extend(x.to_be_bytes()));
            }
            Tag::List(v) => {
                let first = v.first().map_or(0, Tag::type_id);
                let mixed = v.iter().any(|t| t.type_id() != first);
                // 本来就像包过一层的也再包一层，读的时候才分得清
                let wrap = |t: &Tag| mixed || first == 10 && unwrap(t).is_some();
                o.push(if mixed { 10 } else { first });
                count(o, v.len());
                for t in v {
                    if wrap(t) {
                        o.push(t.type_id());
                        string(o, WRAP);
                        t.payload(o);
                        o.push(0);
                    } else {
                        t.payload(o);
                    }
                }
            }
            Tag::Compound(c) => {
                for (k, t) in c {
                    o.push(t.type_id());
                    string(o, k);
                    t.payload(o);
                }
                o.push(0);
            }
        }
    }

    /// [`Self::to_bytes`] 的反面。多出来的、不够的都算错。
    pub fn from_bytes(bytes: &[u8]) -> Result<Tag, String> {
        let mut r = Reader(bytes);
        let ty = r.byte()?;
        let t = r.tag(ty, 0)?;
        if r.0.is_empty() { Ok(t) } else { Err(format!("后面多了 {} 个字节", r.0.len())) }
    }
}

fn unwrap(t: &Tag) -> Option<&Tag> {
    t.as_compound().filter(|c| c.len() == 1)?.get(WRAP)
}

fn count(o: &mut Vec<u8>, n: usize) {
    o.extend((n as i32).to_be_bytes());
}

/// 长度只有两个字节，写不下的截断（原版会写成空的）。
fn string(o: &mut Vec<u8>, s: &str) {
    let mut end = s.len().min(u16::MAX as usize);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    o.extend((end as u16).to_be_bytes());
    o.extend(&s.as_bytes()[..end]);
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let (a, b) = self.0.split_at_checked(n).ok_or("数据不够长")?;
        self.0 = b;
        Ok(a)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().expect("正好这么长"))
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.fixed::<1>()?[0])
    }

    fn string(&mut self) -> Result<String, String> {
        let n = u16::from_be_bytes(self.fixed()?) as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| "文字不是 UTF-8".into())
    }

    /// 有几个；一个至少占 `each` 个字节，写得比剩下的还多就是乱写的，不先占内存。
    fn count(&mut self, each: usize) -> Result<usize, String> {
        let n = i32::from_be_bytes(self.fixed()?);
        usize::try_from(n).ok().filter(|n| n.saturating_mul(each) <= self.0.len()).ok_or_else(|| format!("个数不对：{n}"))
    }

    fn tag(&mut self, ty: u8, depth: usize) -> Result<Tag, String> {
        if depth > MAX_DEPTH {
            return Err("嵌套太深".into());
        }
        Ok(match ty {
            1 => Tag::Byte(self.byte()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.fixed()?)),
            3 => Tag::Int(i32::from_be_bytes(self.fixed()?)),
            4 => Tag::Long(i64::from_be_bytes(self.fixed()?)),
            5 => Tag::Float(f32::from_be_bytes(self.fixed()?)),
            6 => Tag::Double(f64::from_be_bytes(self.fixed()?)),
            7 => {
                let n = self.count(1)?;
                Tag::ByteArray(self.take(n)?.iter().map(|b| *b as i8).collect())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let ty = self.byte()?;
                // 类型 0 的列表只能是空的
                let n = self.count(1)?;
                let list = (0..n).map(|_| self.tag(ty, depth + 1)).collect::<Result<Vec<_>, _>>()?;
                Tag::List(list.into_iter().map(|t| unwrap(&t).cloned().unwrap_or(t)).collect())
            }
            10 => {
                let mut c = Compound::new();
                loop {
                    let ty = self.byte()?;
                    if ty == 0 {
                        break Tag::Compound(c);
                    }
                    let k = self.string()?;
                    let v = self.tag(ty, depth + 1)?;
                    c.insert(k, v);
                }
            }
            11 => {
                let n = self.count(4)?;
                Tag::IntArray((0..n).map(|_| Ok(i32::from_be_bytes(self.fixed()?))).collect::<Result<_, String>>()?)
            }
            12 => {
                let n = self.count(8)?;
                Tag::LongArray((0..n).map(|_| Ok(i64::from_be_bytes(self.fixed()?))).collect::<Result<_, String>>()?)
            }
            _ => return Err(format!("没有第 {ty} 种标签")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Tag {
        super::super::snbt::parse(s).unwrap_or_else(|e| panic!("{s} 应当读得懂：{e:?}"))
    }

    #[test]
    fn 写了读回来一样() {
        let wrapped = |n| Tag::Compound(Compound::from([(WRAP.to_string(), Tag::Int(n))]));
        let list = [
            parse("{}"),
            parse("{a:1b,b:2s,c:3,d:4L,e:5.5f,f:6.25d,g:\"字\",h:[B;1b,-2b],i:[I;3,-4],j:[L;5L,-6L]}"),
            parse("{l:[],m:[1,2],n:[{a:1},{}],o:[[1],[\"x\"]]}"),
            // 混着放的
            parse("{p:[1,\"x\",{a:2}]}"),
            // 本来就只有一个空键的（SNBT 写不出来），单独放和混着放
            Tag::List(vec![wrapped(1), wrapped(2)]),
            Tag::List(vec![Tag::Int(1), wrapped(2)]),
        ];
        for t in list {
            assert_eq!(Tag::from_bytes(&t.to_bytes()).as_ref(), Ok(&t));
        }
    }

    #[test]
    fn 字节和原版一样() {
        // {a:1b}：复合、字节类型、名字长 1、"a"、1、结束
        assert_eq!(parse("{a:1b}").to_bytes(), [10, 1, 0, 1, b'a', 1, 0]);
    }

    #[test]
    fn 乱写的不崩() {
        let whole = parse("{a:[I;1,2,3],b:[{c:\"xyz\"}]}").to_bytes();
        for n in 0..whole.len() {
            assert!(Tag::from_bytes(&whole[..n]).is_err(), "截到 {n} 个字节");
        }
        assert!(Tag::from_bytes(&[11, 0x7f, 0xff, 0xff, 0xff]).is_err(), "个数太大");
        assert!(Tag::from_bytes(&[13]).is_err(), "没有这种");
        let deep: Vec<u8> = std::iter::once(9).chain((0..5000).flat_map(|_| [9, 0, 0, 0, 1])).collect();
        assert!(Tag::from_bytes(&deep).is_err(), "嵌套太深");
    }
}
