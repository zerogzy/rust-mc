//! 包里用的值和它们的 codec。`protocol` 不依赖 `sim`、`game`，引擎的类型由用包的那一侧转成这里的。

use net::Bytes;
use world::id::Identifier;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
pub use crate::codec::byte_buf_codecs::*;
use crate::codec::{StreamCodec, of};

/// 方块坐标 `[x, y, z]`，codec 是 [`BLOCK_POS`]。
pub type BlockPos = [i32; 3];
/// 区块坐标 `[x, z]`，codec 是 [`CHUNK_POS`]。
pub type ChunkPos = [i32; 2];
/// 位置或速度 `[x, y, z]`，codec 是 [`VEC3`]。
pub type Vec3 = [f64; 3];

/// 一条不定形数据最多多少字节（方块实体、物品组件这类）。
pub const MAX_DATA: usize = 2 << 20;

/// 照 `Vec3.STREAM_CODEC`。
pub const VEC3: Vec3Codec = Vec3Codec;
/// 无符号的 VarInt：注册表编号、方块状态、数量这类不会是负数的。
pub const VAR_U32: VarU32 = VarU32;
/// 方块状态，`world::BlockId`。
pub const BLOCK_STATE: VarU32 = VarU32;
/// 不定形的数据，最多 [`MAX_DATA`] 字节。怎么编由用它的那一侧定。
pub const DATA: Data = Data;

#[derive(Clone, Copy, Debug)]
pub struct Vec3Codec;

impl StreamCodec for Vec3Codec {
    type Value = Vec3;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &Vec3) -> Result<(), CodecError> {
        v.iter().for_each(|c| o.write_double(*c));
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<Vec3, CodecError> {
        Ok([i.read_double()?, i.read_double()?, i.read_double()?])
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VarU32;

impl StreamCodec for VarU32 {
    type Value = u32;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &u32) -> Result<(), CodecError> {
        o.write_var_int(*v as i32);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<u32, CodecError> {
        Ok(i.read_var_int()? as u32)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Data;

impl StreamCodec for Data {
    type Value = Bytes;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &Bytes) -> Result<(), CodecError> {
        if v.len() > MAX_DATA {
            return Err(CodecError(format!("{} 字节超过上限 {MAX_DATA}", v.len())));
        }
        o.write_byte_array(v)
    }

    fn decode(&self, i: &mut ByteReader) -> Result<Bytes, CodecError> {
        Ok(Bytes::copy_from_slice(i.read_byte_array_max(MAX_DATA)?))
    }
}

/// 最多 `max` 字节的一段数据。
pub fn bytes(max: usize) -> impl StreamCodec<Value = Bytes> {
    of(
        move |o, v: &Bytes| {
            if v.len() > max {
                return Err(CodecError(format!("{} 字节超过上限 {max}", v.len())));
            }
            o.write_byte_array(v)
        },
        move |i| Ok(Bytes::copy_from_slice(i.read_byte_array_max(max)?)),
    )
}

/// 最多 `max` 个 `long`，照 `ByteBufCodecs.LONG_ARRAY`。
pub fn long_array(max: usize) -> impl StreamCodec<Value = Vec<i64>> {
    list_max(LONG, max)
}

/// 写一个编号连着的枚举和它的 codec（VarInt，超出范围是错误）。照原版的 `readEnum`、`idMapper`。
macro_rules! wire_enum {
    ($(#[$m:meta])* $name:ident / $codec:ident { $($(#[$vm:meta])* $v:ident),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vm])* $v),* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$v),*];
        }

        #[derive(Clone, Copy, Debug)]
        pub struct $codec;

        impl $crate::codec::StreamCodec for $codec {
            type Value = $name;

            fn encode(&self, o: &mut $crate::buf::FriendlyByteBuf, v: &$name) -> Result<(), $crate::buf::CodecError> {
                o.write_var_int(*v as i32);
                Ok(())
            }

            fn decode(&self, i: &mut $crate::buf::ByteReader) -> Result<$name, $crate::buf::CodecError> {
                let n = i.read_var_int()?;
                usize::try_from(n).ok().and_then(|n| $name::ALL.get(n).copied()).ok_or_else(|| {
                    $crate::buf::CodecError(format!("{} 没有第 {n} 项", stringify!($name)))
                })
            }
        }
    };
}
pub(crate) use wire_enum;

/// 写一个字段挨着字段编码的值，和给它 codec 的函数。`字段: 类型 = codec`。
macro_rules! wire_struct {
    ($(#[$m:meta])* $name:ident / $codec:ident { $($(#[$fm:meta])* $f:ident : $t:ty = $c:expr),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }

        fn $codec() -> impl $crate::codec::StreamCodec<Value = $name> {
            $crate::codec::of(
                |o, v: &$name| {
                    $($c.encode(o, &v.$f)?;)*
                    Ok(())
                },
                |i| Ok($name { $($f: $c.decode(i)?),* }),
            )
        }
    };
}
pub(crate) use wire_struct;

/// 一个"编号加内容"的枚举的编号超出范围。
pub(crate) fn no_variant<T>(what: &str, n: i32) -> Result<T, CodecError> {
    Err(CodecError(format!("{what} 没有第 {n} 项")))
}

wire_enum! {
    /// 照 `GameType`。
    GameType / GameTypeCodec { Survival, Creative, Adventure, Spectator }
}
pub const GAME_TYPE: GameTypeCodec = GameTypeCodec;

wire_enum! {
    /// 照 `Direction`，次序是原版的编号。
    Direction / DirectionCodec { Down, Up, North, South, West, East }
}
pub const DIRECTION: DirectionCodec = DirectionCodec;

wire_enum! {
    /// 照 `InteractionHand`。
    InteractionHand / InteractionHandCodec { MainHand, OffHand }
}
pub const INTERACTION_HAND: InteractionHandCodec = InteractionHandCodec;

wire_enum! {
    /// 照 `Difficulty`。
    Difficulty / DifficultyCodec { Peaceful, Easy, Normal, Hard }
}
pub const DIFFICULTY: DifficultyCodec = DifficultyCodec;

wire_enum! {
    /// 照 `EquipmentSlot`，次序是原版枚举的次序。
    EquipmentSlot / EquipmentSlotCodec { MainHand, OffHand, Feet, Legs, Chest, Head, Body, Saddle }
}
pub const EQUIPMENT_SLOT: EquipmentSlotCodec = EquipmentSlotCodec;

wire_enum! {
    /// 照 `SoundSource`。
    SoundSource / SoundSourceCodec { Master, Music, Records, Weather, Blocks, Hostile, Neutral, Players, Ambient, Voice, Ui }
}
pub const SOUND_SOURCE: SoundSourceCodec = SoundSourceCodec;

/// 照 `Holder<SoundEvent>`：注册表里的一个，或者直接写出来。
#[derive(Clone, Debug, PartialEq)]
pub enum SoundHolder {
    /// `sound_event` 注册表里的编号。
    Reference(u32),
    /// `fixed_range`：不管音量，固定传多远。
    Direct { location: Identifier, fixed_range: Option<f32> },
}

/// 照 `SoundEvent.STREAM_CODEC`（`ByteBufCodecs.holder`）：0 后面跟着写出来的，n 是注册表里第 n−1 个。
pub const SOUND_HOLDER: SoundHolderCodec = SoundHolderCodec;

#[derive(Clone, Copy, Debug)]
pub struct SoundHolderCodec;

impl StreamCodec for SoundHolderCodec {
    type Value = SoundHolder;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &SoundHolder) -> Result<(), CodecError> {
        match v {
            SoundHolder::Reference(id) => {
                let n = id.checked_add(1).ok_or_else(|| CodecError(format!("声音编号太大：{id}")))?;
                o.write_var_int(n as i32);
                Ok(())
            }
            SoundHolder::Direct { location, fixed_range } => {
                o.write_var_int(0);
                o.write_identifier(*location)?;
                optional(FLOAT).encode(o, fixed_range)
            }
        }
    }

    fn decode(&self, i: &mut ByteReader) -> Result<SoundHolder, CodecError> {
        Ok(match i.read_var_int()? as u32 {
            0 => SoundHolder::Direct { location: i.read_identifier()?, fixed_range: optional(FLOAT).decode(i)? },
            n => SoundHolder::Reference(n - 1),
        })
    }
}

/// 照 `GlobalPos`：哪个维度的哪一格。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GlobalPos {
    pub dimension: Identifier,
    pub pos: BlockPos,
}

pub const GLOBAL_POS: GlobalPosCodec = GlobalPosCodec;

#[derive(Clone, Copy, Debug)]
pub struct GlobalPosCodec;

impl StreamCodec for GlobalPosCodec {
    type Value = GlobalPos;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &GlobalPos) -> Result<(), CodecError> {
        o.write_identifier(v.dimension)?;
        BLOCK_POS.encode(o, &v.pos)
    }

    fn decode(&self, i: &mut ByteReader) -> Result<GlobalPos, CodecError> {
        Ok(GlobalPos { dimension: i.read_identifier()?, pos: BLOCK_POS.decode(i)? })
    }
}

/// 一叠物品，照 `ItemStack`。空的是 `count == 0`（原版 `OPTIONAL_STREAM_CODEC` 也是这样表示）。
///
/// `components` 是和这种物品默认值不一样的组件，名字照原版（`minecraft:damage`、`minecraft:custom_name` 等），
/// 内容由用它的那一侧编成字节。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ItemStack {
    /// 物品注册表里的编号。
    pub item: u32,
    pub count: i32,
    pub components: Vec<(Identifier, Bytes)>,
}

impl ItemStack {
    /// 计入队列的线上大小上界，包含组件名和内容。
    pub fn wire_bound(&self) -> usize {
        if self.is_empty() { 1 } else { 15 + self.components.iter().map(|(id, b)| 10 + id.as_str().len() + b.len()).sum::<usize>() }
    }

    pub const EMPTY: ItemStack = ItemStack { item: 0, count: 0, components: Vec::new() };

    pub fn new(item: u32, count: i32) -> ItemStack {
        ItemStack { item, count, components: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.count <= 0
    }
}

/// 一叠物品最多带多少个组件。
const MAX_COMPONENTS: usize = 256;

/// 装着的东西，里面的物品又可以装着东西。只有它不受 [`MAX_DATA`] 限制，只看整条消息多大（openspec 变更
/// item-data-ownership，design.md D5）。
const INSIDE: &str = "rust_mc:inside";

fn max_component(id: Identifier) -> usize {
    if id.as_str() == INSIDE { usize::MAX } else { MAX_DATA }
}

pub const ITEM_STACK: ItemStackCodec = ItemStackCodec;

#[derive(Clone, Copy, Debug)]
pub struct ItemStackCodec;

impl StreamCodec for ItemStackCodec {
    type Value = ItemStack;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &ItemStack) -> Result<(), CodecError> {
        if v.is_empty() {
            o.write_var_int(0);
            return Ok(());
        }
        if v.components.len() > MAX_COMPONENTS {
            return Err(CodecError(format!("物品带了 {} 个组件，最多 {MAX_COMPONENTS}", v.components.len())));
        }
        o.write_var_int(v.count);
        o.write_var_int(v.item as i32);
        o.write_count(v.components.len())?;
        for (id, data) in &v.components {
            o.write_identifier(*id)?;
            if data.len() > max_component(*id) {
                return Err(CodecError(format!("组件 {id} 有 {} 字节，超过上限 {MAX_DATA}", data.len())));
            }
            o.write_byte_array(data)?;
        }
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<ItemStack, CodecError> {
        let Some((item, count, n)) = self.decode_head(i)? else { return Ok(ItemStack::EMPTY) };
        let mut components = Vec::with_capacity(n);
        for _ in 0..n {
            let (id, data) = self.decode_component(i)?;
            components.push((id, Bytes::copy_from_slice(data)));
        }
        Ok(ItemStack { item, count, components })
    }
}

/// 分开读，组件的内容不抄出来：盒子套盒子的一层层抄，套得深会抄几百遍。
impl ItemStackCodec {
    /// (物品, 数量, 后面有几个组件)；空的是 `None`。
    pub fn decode_head(&self, i: &mut ByteReader) -> Result<Option<(u32, i32, usize)>, CodecError> {
        let count = i.read_var_int()?;
        if count <= 0 {
            // 空的只有一种写法，解出来再编回去是一样的。
            return if count == 0 { Ok(None) } else { Err(CodecError::new("物品的数量是负数")) };
        }
        let item = i.read_var_int()? as u32;
        Ok(Some((item, count, i.read_count_max(MAX_COMPONENTS)?)))
    }

    pub fn decode_component<'a>(&self, i: &mut ByteReader<'a>) -> Result<(Identifier, &'a [u8]), CodecError> {
        let id = i.read_identifier()?;
        Ok((id, i.read_byte_array_max(max_component(id))?))
    }
}

/// 照 `BlockHitResult`：点中了哪一格的哪一面、面上的哪一点。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockHitResult {
    pub block_pos: BlockPos,
    pub direction: Direction,
    /// 世界坐标。
    pub location: Vec3,
    pub inside: bool,
    pub world_border_hit: bool,
}

pub const BLOCK_HIT_RESULT: BlockHitResultCodec = BlockHitResultCodec;

#[derive(Clone, Copy, Debug)]
pub struct BlockHitResultCodec;

impl StreamCodec for BlockHitResultCodec {
    type Value = BlockHitResult;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &BlockHitResult) -> Result<(), CodecError> {
        BLOCK_POS.encode(o, &v.block_pos)?;
        DIRECTION.encode(o, &v.direction)?;
        VEC3.encode(o, &v.location)?;
        o.write_bool(v.inside);
        o.write_bool(v.world_border_hit);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<BlockHitResult, CodecError> {
        Ok(BlockHitResult {
            block_pos: BLOCK_POS.decode(i)?,
            direction: DIRECTION.decode(i)?,
            location: VEC3.decode(i)?,
            inside: i.read_bool()?,
            world_border_hit: i.read_bool()?,
        })
    }
}

/// 一组标志位写成一个字节；多出来的位是错误。
pub fn flags(mask: u8) -> impl StreamCodec<Value = u8> {
    of(
        move |o, v: &u8| {
            if v & !mask != 0 {
                return Err(CodecError(format!("标志 {v:#x} 超出了 {mask:#x}")));
            }
            o.write_byte(*v);
            Ok(())
        },
        move |i| match i.read_byte()? {
            v if v & !mask == 0 => Ok(v),
            v => Err(CodecError(format!("标志 {v:#x} 超出了 {mask:#x}"))),
        },
    )
}

/// 照 `PositionMoveRotation`：位置、速度、朝向。
#[derive(Clone, Debug, PartialEq)]
pub struct PositionMoveRotation {
    pub position: Vec3,
    pub delta_movement: Vec3,
    pub y_rot: f32,
    pub x_rot: f32,
}

pub const POSITION_MOVE_ROTATION: PositionMoveRotationCodec = PositionMoveRotationCodec;

#[derive(Clone, Copy, Debug)]
pub struct PositionMoveRotationCodec;

impl StreamCodec for PositionMoveRotationCodec {
    type Value = PositionMoveRotation;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &PositionMoveRotation) -> Result<(), CodecError> {
        VEC3.encode(o, &v.position)?;
        VEC3.encode(o, &v.delta_movement)?;
        o.write_float(v.y_rot);
        o.write_float(v.x_rot);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<PositionMoveRotation, CodecError> {
        Ok(PositionMoveRotation {
            position: VEC3.decode(i)?,
            delta_movement: VEC3.decode(i)?,
            y_rot: i.read_float()?,
            x_rot: i.read_float()?,
        })
    }
}

/// 照 `Set<Relative>`：`PositionMoveRotation` 里哪几项是相对当前值的。一位一项，位号照原版。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Relative(pub i32);

impl Relative {
    pub const NONE: Relative = Relative(0);
    pub const X: Relative = Relative(1 << 0);
    pub const Y: Relative = Relative(1 << 1);
    pub const Z: Relative = Relative(1 << 2);
    pub const Y_ROT: Relative = Relative(1 << 3);
    pub const X_ROT: Relative = Relative(1 << 4);
    pub const DELTA_X: Relative = Relative(1 << 5);
    pub const DELTA_Y: Relative = Relative(1 << 6);
    pub const DELTA_Z: Relative = Relative(1 << 7);
    pub const ROTATE_DELTA: Relative = Relative(1 << 8);

    pub const ALL: Relative = Relative(0x1ff);
    pub const ROTATION: Relative = Relative(Self::X_ROT.0 | Self::Y_ROT.0);
    pub const DELTA: Relative =
        Relative(Self::DELTA_X.0 | Self::DELTA_Y.0 | Self::DELTA_Z.0 | Self::ROTATE_DELTA.0);

    /// `other` 的每一位都在里面。
    pub const fn contains(self, other: Relative) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Relative) -> Relative {
        Relative(self.0 | other.0)
    }
}

/// 照 `Relative.SET_STREAM_CODEC`：一个 `int`。原版不认识的位直接丢掉，这里算错误。
pub const RELATIVE_SET: RelativeSetCodec = RelativeSetCodec;

#[derive(Clone, Copy, Debug)]
pub struct RelativeSetCodec;

impl RelativeSetCodec {
    fn check(v: i32) -> Result<(), CodecError> {
        if v & !Relative::ALL.0 != 0 {
            return Err(CodecError(format!("相对标志 {v:#x} 超出了 {:#x}", Relative::ALL.0)));
        }
        Ok(())
    }
}

impl StreamCodec for RelativeSetCodec {
    type Value = Relative;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &Relative) -> Result<(), CodecError> {
        Self::check(v.0)?;
        o.write_int(v.0);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<Relative, CodecError> {
        let v = i.read_int()?;
        Self::check(v)?;
        Ok(Relative(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_bits_like_vanilla_and_extra_bits_rejected() {
        assert_eq!(Relative::ROTATE_DELTA.0, 256);
        assert_eq!(Relative::ROTATION.0, 0b11000);
        assert_eq!(Relative::DELTA.0, 0b1_1110_0000);
        assert!(Relative::ALL.contains(Relative::DELTA.union(Relative::ROTATION)));
        assert!(!Relative::ROTATION.contains(Relative::X));

        let mut o = FriendlyByteBuf::new();
        RELATIVE_SET.encode(&mut o, &Relative::X.union(Relative::ROTATE_DELTA)).expect("编码");
        assert_eq!(o.as_slice(), [0, 0, 1, 1]);
        assert!(RELATIVE_SET.encode(&mut FriendlyByteBuf::new(), &Relative(1 << 9)).is_err());
        assert!(RELATIVE_SET.decode(&mut ByteReader::new(&[0, 0, 2, 0])).is_err());
        assert!(RELATIVE_SET.decode(&mut ByteReader::new(&[0x80, 0, 0, 1])).is_err());
        assert_eq!(RELATIVE_SET.decode(&mut ByteReader::new(&[0, 0, 1, 0xff])), Ok(Relative::ALL));
    }
}
