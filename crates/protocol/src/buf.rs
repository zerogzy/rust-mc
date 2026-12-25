//! 读写字节，照 `net/minecraft/network/FriendlyByteBuf.java` 和 `VarInt`、`VarLong`、`Utf8String`。
//! 定长数都是大端。Java 一个类两头用，这里写的是 [`FriendlyByteBuf`]，读的是 [`ByteReader`]。

use std::fmt;
use std::sync::Arc;

use world::id::Identifier;

use crate::registry::RegistryAccess;
use crate::uuid::Uuid;

/// 字符串默认最长多少个 UTF-16 单位，照 `FriendlyByteBuf.MAX_STRING_LENGTH`。
pub const MAX_STRING_LENGTH: usize = 32767;
/// 按对方声明的个数预分配时的上限，照 `ByteBufCodecs.MAX_INITIAL_COLLECTION_SIZE`。
pub const MAX_INITIAL_COLLECTION_SIZE: usize = 65536;

/// 编码或解码失败。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecError(pub String);

impl CodecError {
    pub fn new(s: impl Into<String>) -> CodecError {
        CodecError(s.into())
    }
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CodecError {}

/// 往后接着写的缓冲。
#[derive(Clone, Default)]
pub struct FriendlyByteBuf {
    data: Vec<u8>,
    registries: Option<Arc<RegistryAccess>>,
}

macro_rules! write_number {
    ($($name:ident $t:ty),*) => {$(
        pub fn $name(&mut self, v: $t) {
            self.data.extend_from_slice(&v.to_be_bytes());
        }
    )*};
}

impl FriendlyByteBuf {
    pub fn new() -> FriendlyByteBuf {
        FriendlyByteBuf::default()
    }

    /// 接在 `data` 后面写；`registries` 给按注册表编号写的编码用。
    pub fn with(data: Vec<u8>, registries: Option<Arc<RegistryAccess>>) -> FriendlyByteBuf {
        FriendlyByteBuf { data, registries }
    }

    pub fn registries(&self) -> Option<&Arc<RegistryAccess>> {
        self.registries.as_ref()
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.data
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn into_vec(self) -> Vec<u8> {
        self.data
    }

    write_number!(write_byte u8, write_short i16, write_int i32, write_long i64, write_float f32, write_double f64);

    pub fn write_bool(&mut self, v: bool) {
        self.data.push(v as u8);
    }

    /// 原样写，不带长度。
    pub fn write_bytes(&mut self, v: &[u8]) {
        self.data.extend_from_slice(v);
    }

    pub fn write_var_int(&mut self, v: i32) {
        self.write_var(v as u32 as u64);
    }

    pub fn write_var_long(&mut self, v: i64) {
        self.write_var(v as u64);
    }

    fn write_var(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.data.push(v as u8 | 0x80);
            v >>= 7;
        }
        self.data.push(v as u8);
    }

    /// 个数或长度，写成 VarInt。
    pub fn write_count(&mut self, n: usize) -> Result<(), CodecError> {
        let n = i32::try_from(n).map_err(|_| CodecError(format!("个数 {n} 太大")))?;
        self.write_var_int(n);
        Ok(())
    }

    pub fn write_byte_array(&mut self, v: &[u8]) -> Result<(), CodecError> {
        self.write_count(v.len())?;
        self.write_bytes(v);
        Ok(())
    }

    pub fn write_utf(&mut self, s: &str) -> Result<(), CodecError> {
        self.write_utf_max(s, MAX_STRING_LENGTH)
    }

    /// `max` 按 UTF-16 单位算，和 Java 的 `String.length()` 一样。
    pub fn write_utf_max(&mut self, s: &str, max: usize) -> Result<(), CodecError> {
        if s.len() > max && s.encode_utf16().count() > max {
            return Err(CodecError(format!("字符串太长：超过 {max} 个字符")));
        }
        self.write_byte_array(s.as_bytes())
    }

    pub fn write_identifier(&mut self, id: Identifier) -> Result<(), CodecError> {
        self.write_utf(id.as_str())
    }

    pub fn write_uuid(&mut self, id: Uuid) {
        self.data.extend_from_slice(&id.0.to_be_bytes());
    }
}

/// 从一段字节里依次读。
pub struct ByteReader<'a> {
    data: &'a [u8],
    registries: Option<&'a Arc<RegistryAccess>>,
    /// 可以登记没见过的名字。服务端读客户端发来的东西时不可以，见 design.md D5。
    intern: bool,
}

macro_rules! read_number {
    ($($name:ident $t:ty),*) => {$(
        pub fn $name(&mut self) -> Result<$t, CodecError> {
            Ok(<$t>::from_be_bytes(self.read_array()?))
        }
    )*};
}

impl<'a> ByteReader<'a> {
    pub fn new(data: &'a [u8]) -> ByteReader<'a> {
        ByteReader { data, registries: None, intern: true }
    }

    /// `registries` 给按注册表编号读的编码用；`intern` 为假时没见过的 `Identifier` 算错误。
    pub fn with(data: &'a [u8], registries: Option<&'a Arc<RegistryAccess>>, intern: bool) -> ByteReader<'a> {
        ByteReader { data, registries, intern }
    }

    pub fn registries(&self) -> Option<&'a Arc<RegistryAccess>> {
        self.registries
    }

    pub fn remaining(&self) -> usize {
        self.data.len()
    }

    pub fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
        let (head, tail) = self
            .data
            .split_at_checked(n)
            .ok_or_else(|| CodecError(format!("要读 {n} 字节，只剩 {} 字节", self.data.len())))?;
        self.data = tail;
        Ok(head)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], CodecError> {
        Ok(self.read_bytes(N)?.try_into().expect("长度正好"))
    }

    read_number!(read_byte u8, read_short i16, read_int i32, read_long i64, read_float f32, read_double f64);

    /// 不是 0 就是真，照 `ByteBuf.readBoolean`。
    pub fn read_bool(&mut self) -> Result<bool, CodecError> {
        Ok(self.read_byte()? != 0)
    }

    pub fn read_var_int(&mut self) -> Result<i32, CodecError> {
        Ok(self.read_var(5, "VarInt")? as u32 as i32)
    }

    pub fn read_var_long(&mut self) -> Result<i64, CodecError> {
        Ok(self.read_var(10, "VarLong")? as i64)
    }

    fn read_var(&mut self, max: u32, name: &str) -> Result<u64, CodecError> {
        let mut v = 0;
        for i in 0..max {
            let b = self.read_byte()?;
            v |= ((b & 0x7f) as u64) << (i * 7);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(CodecError(format!("{name} 太长")))
    }

    /// 元素个数。一个元素至少占一个字节，所以比剩下的字节还多就是坏数据。
    pub fn read_count(&mut self) -> Result<usize, CodecError> {
        self.read_count_max(usize::MAX)
    }

    pub fn read_count_max(&mut self, max: usize) -> Result<usize, CodecError> {
        let n = self.read_var_int()?;
        let n = usize::try_from(n).map_err(|_| CodecError(format!("个数是负的：{n}")))?;
        if n > max {
            return Err(CodecError(format!("个数 {n} 超过上限 {max}")));
        }
        if n > self.data.len() {
            return Err(CodecError(format!("个数 {n} 比剩下的 {} 字节还多", self.data.len())));
        }
        Ok(n)
    }

    pub fn read_byte_array(&mut self) -> Result<&'a [u8], CodecError> {
        self.read_byte_array_max(usize::MAX)
    }

    pub fn read_byte_array_max(&mut self, max: usize) -> Result<&'a [u8], CodecError> {
        let n = self.read_count_max(max)?;
        self.read_bytes(n)
    }

    pub fn read_utf(&mut self) -> Result<String, CodecError> {
        self.read_str(MAX_STRING_LENGTH).map(str::to_owned)
    }

    pub fn read_utf_max(&mut self, max: usize) -> Result<String, CodecError> {
        self.read_str(max).map(str::to_owned)
    }

    /// `max` 按 UTF-16 单位算；字节数的上限是它的 3 倍，照 `ByteBufUtil.utf8MaxBytes`。
    pub fn read_str(&mut self, max: usize) -> Result<&'a str, CodecError> {
        let bytes = self.read_byte_array_max(max.saturating_mul(3))?;
        let s = std::str::from_utf8(bytes).map_err(|_| CodecError::new("字符串不是 UTF-8"))?;
        if s.len() > max && s.encode_utf16().count() > max {
            return Err(CodecError(format!("字符串太长：超过 {max} 个字符")));
        }
        Ok(s)
    }

    pub fn read_identifier(&mut self) -> Result<Identifier, CodecError> {
        let s = self.read_str(MAX_STRING_LENGTH)?;
        if self.intern {
            Identifier::parse(s).map_err(|e| CodecError(e.0))
        } else {
            Identifier::get(s).ok_or_else(|| CodecError(format!("没有叫“{}”的东西", shorten(s))))
        }
    }

    pub fn read_uuid(&mut self) -> Result<Uuid, CodecError> {
        Ok(Uuid(u128::from_be_bytes(self.read_array()?)))
    }
}

/// 对方发来的字符串放进错误信息之前截短。
pub(crate) fn shorten(s: &str) -> &str {
    s.char_indices().nth(100).map_or(s, |(i, _)| &s[..i])
}
