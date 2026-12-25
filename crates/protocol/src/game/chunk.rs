//! 区块和光照。

use net::Bytes;

use super::AddGamePacket;
use super::testing::{Sample, s2c};
use super::types::*;
use crate::codec::{StreamCodec, of};
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const CHUNK: PacketSpec = PacketSpec::on(PacketChannel::Chunk);

/// 照 `ClientboundLevelChunkPacketData.TWO_MEGABYTES`。
pub const MAX_CHUNK_BUFFER: usize = 2 << 20;
/// 一个区块最多带多少个方块实体：一列 16×16，高度最多 4064 格（`DimensionType.Y_SIZE`）。
pub const MAX_BLOCK_ENTITIES: usize = 16 * 16 * 4064;
/// 光照的一层，照 `DataLayer.SIZE`。
pub const LIGHT_LAYER_SIZE: usize = 2048;
/// 一列最多多少个光照分段（4064 / 16 加上下各一段）。
const MAX_LIGHT_SECTIONS: usize = 256;
/// 位集最多多少个 `long`。
const MAX_MASK_WORDS: usize = 8;
/// 高度图：种类最多几种、一张最多多少个 `long`（256 个值、每个最多 13 位）。
const MAX_HEIGHTMAPS: usize = 16;
const MAX_HEIGHTMAP_WORDS: usize = 64;

/// 照 `ClientboundLevelChunkPacketData.BlockEntityInfo`。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockEntityInfo {
    /// 高 4 位是区块里的 x，低 4 位是 z。
    pub packed_xz: u8,
    pub y: i16,
    /// `block_entity_type` 注册表里的编号。
    pub ty: u32,
    /// 给客户端的那部分数据，怎么编由 `game` 定。
    pub tag: Option<Bytes>,
}

fn block_entity_info() -> impl StreamCodec<Value = BlockEntityInfo> {
    of(
        |o, v: &BlockEntityInfo| {
            o.write_byte(v.packed_xz);
            o.write_short(v.y);
            VAR_U32.encode(o, &v.ty)?;
            optional(DATA).encode(o, &v.tag)
        },
        |i| {
            Ok(BlockEntityInfo {
                packed_xz: i.read_byte()?,
                y: i.read_short()?,
                ty: VAR_U32.decode(i)?,
                tag: optional(DATA).decode(i)?,
            })
        },
    )
}

/// 照 `ClientboundLevelChunkPacketData`。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ClientboundLevelChunkPacketData {
    /// （`Heightmap.Types` 的编号，压紧的数据）。
    pub heightmaps: Vec<(u32, Vec<i64>)>,
    /// 各个分段的方块和群系，怎么编由 `game` 定（原版是 `LevelChunkSection.write`）。一个区块只编一次，发给很多人。
    pub buffer: Bytes,
    pub block_entities_data: Vec<BlockEntityInfo>,
}

fn chunk_data() -> impl StreamCodec<Value = ClientboundLevelChunkPacketData> {
    let heightmap = || {
        of(
            |o, v: &(u32, Vec<i64>)| {
                VAR_U32.encode(o, &v.0)?;
                long_array(MAX_HEIGHTMAP_WORDS).encode(o, &v.1)
            },
            |i| Ok((VAR_U32.decode(i)?, long_array(MAX_HEIGHTMAP_WORDS).decode(i)?)),
        )
    };
    of(
        move |o, v: &ClientboundLevelChunkPacketData| {
            list_max(heightmap(), MAX_HEIGHTMAPS).encode(o, &v.heightmaps)?;
            bytes(MAX_CHUNK_BUFFER).encode(o, &v.buffer)?;
            list_max(block_entity_info(), MAX_BLOCK_ENTITIES).encode(o, &v.block_entities_data)
        },
        move |i| {
            Ok(ClientboundLevelChunkPacketData {
                heightmaps: list_max(heightmap(), MAX_HEIGHTMAPS).decode(i)?,
                buffer: bytes(MAX_CHUNK_BUFFER).decode(i)?,
                block_entities_data: list_max(block_entity_info(), MAX_BLOCK_ENTITIES).decode(i)?,
            })
        },
    )
}

/// 照 `ClientboundLightUpdatePacketData`。四个位集是 `BitSet.toLongArray` 的样子，第 n 位对应从最低的光照分段数起第 n 段。
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ClientboundLightUpdatePacketData {
    pub sky_y_mask: Vec<i64>,
    pub block_y_mask: Vec<i64>,
    pub empty_sky_y_mask: Vec<i64>,
    pub empty_block_y_mask: Vec<i64>,
    /// 每层 [`LIGHT_LAYER_SIZE`] 字节，次序是 `sky_y_mask` 里置位的次序。
    pub sky_updates: Vec<Bytes>,
    pub block_updates: Vec<Bytes>,
}

fn light_data() -> impl StreamCodec<Value = ClientboundLightUpdatePacketData> {
    let mask = || long_array(MAX_MASK_WORDS);
    let layers = || list_max(bytes(LIGHT_LAYER_SIZE), MAX_LIGHT_SECTIONS);
    of(
        move |o, v: &ClientboundLightUpdatePacketData| {
            mask().encode(o, &v.sky_y_mask)?;
            mask().encode(o, &v.block_y_mask)?;
            mask().encode(o, &v.empty_sky_y_mask)?;
            mask().encode(o, &v.empty_block_y_mask)?;
            layers().encode(o, &v.sky_updates)?;
            layers().encode(o, &v.block_updates)
        },
        move |i| {
            Ok(ClientboundLightUpdatePacketData {
                sky_y_mask: mask().decode(i)?,
                block_y_mask: mask().decode(i)?,
                empty_sky_y_mask: mask().decode(i)?,
                empty_block_y_mask: mask().decode(i)?,
                sky_updates: layers().decode(i)?,
                block_updates: layers().decode(i)?,
            })
        },
    )
}

impl ClientboundLightUpdatePacketData {
    fn size(&self) -> usize {
        (self.sky_updates.len() + self.block_updates.len()) * (LIGHT_LAYER_SIZE + 2) + 64
    }
}

game_packet! {
    /// 一整个区块，带光照。
    "minecraft:level_chunk_with_light" ClientboundLevelChunkWithLight {
        x: i32 = INT,
        z: i32 = INT,
        chunk_data: ClientboundLevelChunkPacketData = chunk_data(),
        light_data: ClientboundLightUpdatePacketData = light_data(),
    }
    size(p) {
        let data = &p.chunk_data;
        let block_entities: usize = data.block_entities_data.iter().map(|b| 8 + b.tag.as_ref().map_or(0, |t| t.len())).sum();
        let heightmaps: usize = data.heightmaps.iter().map(|h| 4 + h.1.len() * 8).sum();
        16 + data.buffer.len() + block_entities + heightmaps + p.light_data.size()
    }
}

game_packet! {
    /// 这个区块不用留了。
    "minecraft:forget_level_chunk" ClientboundForgetLevelChunk {
        pos: ChunkPos = CHUNK_POS,
    }
}

game_packet! {
    /// 客户端留区块的范围以哪个区块为中心。
    "minecraft:set_chunk_cache_center" ClientboundSetChunkCacheCenter {
        x: i32 = VAR_INT,
        z: i32 = VAR_INT,
    }
}

game_packet! {
    "minecraft:set_chunk_cache_radius" ClientboundSetChunkCacheRadius {
        radius: i32 = VAR_INT,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundLevelChunkWithLight>(CHUNK.compress())
        .add::<ClientboundForgetLevelChunk>(CHUNK)
        .add::<ClientboundSetChunkCacheCenter>(CHUNK)
        .add::<ClientboundSetChunkCacheRadius>(CHUNK)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    let layer = |v: u8| Bytes::from(vec![v; LIGHT_LAYER_SIZE]);
    vec![
        s2c(ClientboundLevelChunkWithLight {
            x: -3,
            z: 1_875_000,
            chunk_data: ClientboundLevelChunkPacketData {
                heightmaps: vec![(1, vec![-1, 0, i64::MAX]), (4, vec![7; 37])],
                buffer: Bytes::from((0..=255u8).cycle().take(3000).collect::<Vec<_>>()),
                block_entities_data: vec![
                    BlockEntityInfo { packed_xz: 0xf3, y: -64, ty: 2, tag: Some(Bytes::from_static(b"\x01\x02\x03")) },
                    BlockEntityInfo { packed_xz: 0, y: 319, ty: 0, tag: None },
                ],
            },
            light_data: ClientboundLightUpdatePacketData {
                sky_y_mask: vec![0b110],
                block_y_mask: vec![0b10],
                empty_sky_y_mask: vec![1],
                empty_block_y_mask: vec![],
                sky_updates: vec![layer(0xff), layer(0x0f)],
                block_updates: vec![layer(0x30)],
            },
        }),
        s2c(ClientboundLevelChunkWithLight { x: 0, z: 0, chunk_data: Default::default(), light_data: Default::default() }),
        s2c(ClientboundForgetLevelChunk { pos: [-1, 2] }),
        s2c(ClientboundSetChunkCacheCenter { x: -100, z: 100 }),
        s2c(ClientboundSetChunkCacheRadius { radius: 12 }),
    ]
}
