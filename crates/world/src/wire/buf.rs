//! 读写字节。整数是 VarInt（每字节 7 位，低的在前），定长数大端，和 `protocol` 的一样；`world` 不依赖它，自己写一份小的。

/// 对方给的字节不对。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireError(pub String);

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WireError {}

pub(super) fn bad<T>(what: impl Into<String>) -> Result<T, WireError> {
    Err(WireError(what.into()))
}

pub(super) fn put_var(o: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        o.push(v as u8 | 0x80);
        v >>= 7;
    }
    o.push(v as u8);
}

pub(super) fn put_str(o: &mut Vec<u8>, s: &str) {
    put_var(o, s.len() as u32);
    o.extend_from_slice(s.as_bytes());
}

pub(super) struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let Some((head, rest)) = self.0.split_at_checked(n) else { return bad("字节不够") };
        self.0 = rest;
        Ok(head)
    }

    pub fn byte(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }

    pub fn array<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        Ok(self.take(N)?.try_into().unwrap())
    }

    pub fn var(&mut self) -> Result<u32, WireError> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.byte()?;
            if i == 4 && b > 0x0F {
                break;
            }
            v |= ((b & 0x7F) as u32) << (i * 7);
            if b < 0x80 {
                return Ok(v);
            }
        }
        bad("整数太长")
    }

    /// 后面有几项，最多 `max` 项。每项至少占一个字节，剩下的字节不够就是错的，不用先按它申请内存。
    pub fn count(&mut self, max: usize) -> Result<usize, WireError> {
        let n = self.var()? as usize;
        if n > max || n > self.0.len() { bad(format!("声明了 {n} 项")) } else { Ok(n) }
    }

    pub fn str(&mut self, max: usize) -> Result<&'a str, WireError> {
        let n = self.count(max)?;
        std::str::from_utf8(self.take(n)?).or_else(|_| bad("名字不是 UTF-8"))
    }

    /// 读完了，不能有剩的。
    pub fn end(self) -> Result<(), WireError> {
        if self.0.is_empty() { Ok(()) } else { bad(format!("末尾多出 {} 字节", self.0.len())) }
    }
}
