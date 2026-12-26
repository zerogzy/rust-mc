//! 一种值怎么写成字节、怎么读回来，照 `net/minecraft/network/codec`。

use std::hash::Hash;
use std::marker::PhantomData;
use std::sync::Arc;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};

/// 照 `StreamCodec`。组合的写法见 [`of`] 和 [`byte_buf_codecs`]。
pub trait StreamCodec: Send + Sync + 'static {
    type Value;

    fn encode(&self, out: &mut FriendlyByteBuf, value: &Self::Value) -> Result<(), CodecError>;
    fn decode(&self, input: &mut ByteReader) -> Result<Self::Value, CodecError>;

    /// 照 `StreamCodec.map`：换一种类型，两个方向各给一个转换。
    fn map<O, T, F>(self, to: T, from: F) -> Map<Self, O, T, F>
    where
        Self: Sized,
        T: Fn(Self::Value) -> O + Send + Sync + 'static,
        F: Fn(&O) -> Self::Value + Send + Sync + 'static,
    {
        Map { inner: self, to, from, value: PhantomData }
    }
}

/// 用两个函数拼一个 codec，照 `StreamCodec.of`、`StreamCodec.composite`。
///
/// ```
/// use protocol::codec::{StreamCodec, byte_buf_codecs::VAR_INT, of};
/// struct Pos { x: i32, z: i32 }
/// let codec = of(
///     |out, p: &Pos| { VAR_INT.encode(out, &p.x)?; VAR_INT.encode(out, &p.z) },
///     |input| Ok(Pos { x: VAR_INT.decode(input)?, z: VAR_INT.decode(input)? }),
/// );
/// ```
pub fn of<V, E, D>(encode: E, decode: D) -> Of<V, E, D>
where
    V: 'static,
    E: Fn(&mut FriendlyByteBuf, &V) -> Result<(), CodecError> + Send + Sync + 'static,
    D: Fn(&mut ByteReader) -> Result<V, CodecError> + Send + Sync + 'static,
{
    Of { encode, decode, value: PhantomData }
}

/// 没有内容的值，照 `StreamCodec.unit`。
pub fn unit<V: Clone + Send + Sync + 'static>(value: V) -> Unit<V> {
    Unit(value)
}

pub struct Of<V, E, D> {
    encode: E,
    decode: D,
    value: PhantomData<fn() -> V>,
}

impl<V, E, D> StreamCodec for Of<V, E, D>
where
    V: 'static,
    E: Fn(&mut FriendlyByteBuf, &V) -> Result<(), CodecError> + Send + Sync + 'static,
    D: Fn(&mut ByteReader) -> Result<V, CodecError> + Send + Sync + 'static,
{
    type Value = V;

    fn encode(&self, out: &mut FriendlyByteBuf, value: &V) -> Result<(), CodecError> {
        (self.encode)(out, value)
    }

    fn decode(&self, input: &mut ByteReader) -> Result<V, CodecError> {
        (self.decode)(input)
    }
}

pub struct Unit<V>(V);

impl<V: Clone + Send + Sync + 'static> StreamCodec for Unit<V> {
    type Value = V;

    fn encode(&self, _: &mut FriendlyByteBuf, _: &V) -> Result<(), CodecError> {
        Ok(())
    }

    fn decode(&self, _: &mut ByteReader) -> Result<V, CodecError> {
        Ok(self.0.clone())
    }
}

pub struct Map<C, O, T, F> {
    inner: C,
    to: T,
    from: F,
    value: PhantomData<fn() -> O>,
}

impl<C, O, T, F> StreamCodec for Map<C, O, T, F>
where
    C: StreamCodec,
    O: 'static,
    T: Fn(C::Value) -> O + Send + Sync + 'static,
    F: Fn(&O) -> C::Value + Send + Sync + 'static,
{
    type Value = O;

    fn encode(&self, out: &mut FriendlyByteBuf, value: &O) -> Result<(), CodecError> {
        self.inner.encode(out, &(self.from)(value))
    }

    fn decode(&self, input: &mut ByteReader) -> Result<O, CodecError> {
        Ok((self.to)(self.inner.decode(input)?))
    }
}

impl<C: StreamCodec> StreamCodec for Arc<C> {
    type Value = C::Value;

    fn encode(&self, out: &mut FriendlyByteBuf, value: &C::Value) -> Result<(), CodecError> {
        (**self).encode(out, value)
    }

    fn decode(&self, input: &mut ByteReader) -> Result<C::Value, CodecError> {
        (**self).decode(input)
    }
}

/// 现成的 codec，照 `ByteBufCodecs`。
pub mod byte_buf_codecs {
    use std::collections::HashMap;

    use world::id::Identifier;

    use super::*;
    use crate::buf::MAX_INITIAL_COLLECTION_SIZE;
    use crate::component::Component as Text;
    use crate::uuid::{GameProfile as Profile, Property, Uuid as Id};

    /// 玩家名最长多少个字符，照 `Player.MAX_NAME_LENGTH`。
    pub const MAX_PLAYER_NAME: usize = 16;
    /// 一份档案最多几条属性。
    const MAX_PROPERTIES: usize = 16;

    macro_rules! simple {
        ($($(#[$m:meta])* $name:ident: $ty:ident = $v:ty, |$o:ident, $x:ident| $enc:expr, |$i:ident| $dec:expr;)*) => {$(
            #[derive(Clone, Copy, Debug)]
            pub struct $ty;
            $(#[$m])*
            pub const $name: $ty = $ty;
            impl StreamCodec for $ty {
                type Value = $v;
                fn encode(&self, $o: &mut FriendlyByteBuf, $x: &$v) -> Result<(), CodecError> { $enc }
                fn decode(&self, $i: &mut ByteReader) -> Result<$v, CodecError> { $dec }
            }
        )*};
    }

    simple! {
        BOOL: Bool = bool, |o, v| { o.write_bool(*v); Ok(()) }, |i| i.read_bool();
        BYTE: Byte = u8, |o, v| { o.write_byte(*v); Ok(()) }, |i| i.read_byte();
        SHORT: Short = i16, |o, v| { o.write_short(*v); Ok(()) }, |i| i.read_short();
        INT: Int = i32, |o, v| { o.write_int(*v); Ok(()) }, |i| i.read_int();
        LONG: Long = i64, |o, v| { o.write_long(*v); Ok(()) }, |i| i.read_long();
        FLOAT: Float = f32, |o, v| { o.write_float(*v); Ok(()) }, |i| i.read_float();
        DOUBLE: Double = f64, |o, v| { o.write_double(*v); Ok(()) }, |i| i.read_double();
        VAR_INT: VarInt = i32, |o, v| { o.write_var_int(*v); Ok(()) }, |i| i.read_var_int();
        VAR_LONG: VarLong = i64, |o, v| { o.write_var_long(*v); Ok(()) }, |i| i.read_var_long();
        /// VarInt 长度加内容。
        BYTE_ARRAY: ByteArray = Vec<u8>, |o, v| o.write_byte_array(v), |i| Ok(i.read_byte_array()?.to_vec());
        /// 最长 32767 个字符。
        STRING_UTF8: StringUtf8 = String, |o, v| o.write_utf(v), |i| i.read_utf();
        PLAYER_NAME: PlayerName = String, |o, v| o.write_utf_max(v, MAX_PLAYER_NAME), |i| i.read_utf_max(MAX_PLAYER_NAME);
        /// 服务端读客户端发来的时，没见过的名字算错误（design.md D5）。
        IDENTIFIER: IdentifierCodec = Identifier, |o, v| o.write_identifier(*v), |i| i.read_identifier();
        UUID: UuidCodec = Id, |o, v| { o.write_uuid(*v); Ok(()) }, |i| i.read_uuid();
        GAME_PROFILE: GameProfileCodec = Profile,
            |o, v| { NAME_AND_ID.encode(o, v)?; PROPERTIES.encode(o, &v.properties) },
            |i| {
                let p = NAME_AND_ID.decode(i)?;
                Ok(Profile { properties: PROPERTIES.decode(i)?, ..p })
            };
        /// 只有 id 和名字，属性不发。
        NAME_AND_ID: NameAndId = Profile,
            |o, v| { o.write_uuid(v.id); PLAYER_NAME.encode(o, &v.name) },
            |i| Ok(Profile { id: i.read_uuid()?, name: PLAYER_NAME.decode(i)?, properties: Vec::new() });
        /// 照 `GAME_PROFILE_PROPERTIES`。
        PROPERTIES: Properties = Vec<Property>,
            |o, v| {
                if v.len() > MAX_PROPERTIES {
                    return Err(CodecError(format!("档案有 {} 条属性，最多 {MAX_PROPERTIES}", v.len())));
                }
                o.write_var_int(v.len() as i32);
                v.iter().try_for_each(|p| {
                    o.write_utf_max(&p.name, 64)?;
                    o.write_utf(&p.value)?;
                    o.write_bool(p.signature.is_some());
                    p.signature.as_ref().map_or(Ok(()), |s| o.write_utf_max(s, 1024))
                })
            },
            |i| {
                let n = i.read_count_max(MAX_PROPERTIES)?;
                (0..n).map(|_| Ok(Property {
                    name: i.read_utf_max(64)?,
                    value: i.read_utf()?,
                    signature: if i.read_bool()? { Some(i.read_utf_max(1024)?) } else { None },
                })).collect()
            };
        COMPONENT: ComponentCodec = Text, |o, v| v.encode(o), |i| Text::decode(i);
        /// 方块坐标 `[x, y, z]`，照 `BlockPos.asLong`：x、z 各 26 位，y 12 位。
        BLOCK_POS: BlockPos = [i32; 3], |o, v| {
            let [x, y, z] = v.map(|c| c as i64);
            o.write_long((x & 0x3ff_ffff) << 38 | (z & 0x3ff_ffff) << 12 | y & 0xfff);
            Ok(())
        }, |i| {
            let v = i.read_long()?;
            Ok([(v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32])
        };
        /// 区块坐标 `[x, z]`，照 `ChunkPos.pack`。
        CHUNK_POS: ChunkPos = [i32; 2],
            |o, v| { o.write_long(v[0] as u32 as i64 | (v[1] as i64) << 32); Ok(()) },
            |i| { let v = i.read_long()?; Ok([v as i32, (v >> 32) as i32]) };
    }

    /// 最长 `max` 个字符的字符串，照 `ByteBufCodecs.stringUtf8`。
    pub fn string_utf8(max: usize) -> impl StreamCodec<Value = String> {
        of(move |o, v: &String| o.write_utf_max(v, max), move |i| i.read_utf_max(max))
    }

    /// 最长 `max` 字节的字节数组。
    pub fn byte_array(max: usize) -> impl StreamCodec<Value = Vec<u8>> {
        of(
            move |o, v: &Vec<u8>| {
                if v.len() > max {
                    return Err(CodecError(format!("{} 字节超过上限 {max}", v.len())));
                }
                o.write_byte_array(v)
            },
            move |i| Ok(i.read_byte_array_max(max)?.to_vec()),
        )
    }

    /// 一个布尔，真的话后面是值，照 `ByteBufCodecs.optional`、`FriendlyByteBuf.writeNullable`。
    pub fn optional<C: StreamCodec>(c: C) -> impl StreamCodec<Value = Option<C::Value>>
    where
        C::Value: 'static,
    {
        let c = Arc::new(c);
        let d = c.clone();
        of(
            move |o, v: &Option<C::Value>| {
                o.write_bool(v.is_some());
                v.as_ref().map_or(Ok(()), |v| c.encode(o, v))
            },
            move |i| if i.read_bool()? { d.decode(i).map(Some) } else { Ok(None) },
        )
    }

    /// 个数加元素，照 `ByteBufCodecs.list`。
    pub fn list<C: StreamCodec>(c: C) -> impl StreamCodec<Value = Vec<C::Value>>
    where
        C::Value: 'static,
    {
        list_max(c, i32::MAX as usize)
    }

    /// 最多 `max` 个元素的列表。
    pub fn list_max<C: StreamCodec>(c: C, max: usize) -> impl StreamCodec<Value = Vec<C::Value>>
    where
        C::Value: 'static,
    {
        let c = Arc::new(c);
        let d = c.clone();
        of(
            move |o, v: &Vec<C::Value>| {
                if v.len() > max {
                    return Err(CodecError(format!("个数 {} 超过上限 {max}", v.len())));
                }
                o.write_count(v.len())?;
                v.iter().try_for_each(|e| c.encode(o, e))
            },
            move |i| {
                let n = i.read_count_max(max)?;
                let mut v = Vec::with_capacity(n.min(MAX_INITIAL_COLLECTION_SIZE));
                for _ in 0..n {
                    v.push(d.decode(i)?);
                }
                Ok(v)
            },
        )
    }

    /// 个数加一对对键和值，照 `ByteBufCodecs.map`。次序不保证。
    pub fn map<K, V>(k: K, v: V) -> impl StreamCodec<Value = HashMap<K::Value, V::Value>>
    where
        K: StreamCodec<Value: Eq + Hash + 'static>,
        V: StreamCodec<Value: 'static>,
    {
        let c = Arc::new((k, v));
        let d = c.clone();
        of(
            move |o, m: &HashMap<K::Value, V::Value>| {
                o.write_count(m.len())?;
                m.iter().try_for_each(|(k, v)| {
                    c.0.encode(o, k)?;
                    c.1.encode(o, v)
                })
            },
            move |i| {
                let n = i.read_count()?;
                let mut m = HashMap::with_capacity(n.min(MAX_INITIAL_COLLECTION_SIZE));
                for _ in 0..n {
                    let k = d.0.decode(i)?;
                    m.insert(k, d.1.decode(i)?);
                }
                Ok(m)
            },
        )
    }

    /// 二选一。
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Either<L, R> {
        Left(L),
        Right(R),
    }

    /// 布尔真是左边，照 `ByteBufCodecs.either`。
    pub fn either<L, R>(l: L, r: R) -> impl StreamCodec<Value = Either<L::Value, R::Value>>
    where
        L: StreamCodec<Value: 'static>,
        R: StreamCodec<Value: 'static>,
    {
        let c = Arc::new((l, r));
        let d = c.clone();
        of(
            move |o, v: &Either<L::Value, R::Value>| match v {
                Either::Left(v) => {
                    o.write_bool(true);
                    c.0.encode(o, v)
                }
                Either::Right(v) => {
                    o.write_bool(false);
                    c.1.encode(o, v)
                }
            },
            move |i| Ok(if i.read_bool()? { Either::Left(d.0.decode(i)?) } else { Either::Right(d.1.decode(i)?) }),
        )
    }

    /// 注册表里的名字写成编号，照 `ByteBufCodecs.registry`。只能在游戏阶段用，那时两端的编号已经对上。
    pub fn registry(key: Identifier) -> impl StreamCodec<Value = Identifier> {
        let missing = move || CodecError(format!("没有注册表 {key}"));
        of(
            move |o, v: &Identifier| {
                let r = o.registries().and_then(|r| r.registry(key)).ok_or_else(missing)?;
                let id = r.id_of(*v).ok_or_else(|| CodecError(format!("{key} 里没有 {v}")))?;
                o.write_var_int(id as i32);
                Ok(())
            },
            move |i| {
                let r = i.registries().and_then(|r| r.registry(key)).ok_or_else(missing)?;
                let id = i.read_var_int()?;
                r.by_id(id as u32).ok_or_else(|| CodecError(format!("{key} 里没有编号 {id}")))
            },
        )
    }
}
