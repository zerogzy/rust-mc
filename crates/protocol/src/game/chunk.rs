//! 区块和光照。

use std::any::Any;
use std::sync::{Arc, OnceLock};

use net::Bytes;

use super::AddGamePacket;
use super::testing::{Sample, c2s, s2c};
use super::types::*;
use crate::codec::{StreamCodec, of};
use crate::info::{AnyPacket, PacketChannel, PacketSpec, ProtocolInfoBuilder};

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

pub(super) fn light_data() -> impl StreamCodec<Value = ClientboundLightUpdatePacketData> {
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
    pub(super) fn size(&self) -> usize {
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

/// 整列的内容：手里现成的，或者收到的字节。克隆的共用一份，字节只编一次（openspec 变更 chunk-wire，design.md D5）。
#[derive(Clone)]
pub struct ChunkBody(Arc<Body>);

struct Body {
    /// 现成的对象，和怎么编成字节。
    local: Option<(AnyPacket, fn(&(dyn Any + Send + Sync)) -> Vec<u8>)>,
    bytes: OnceLock<Bytes>,
}

impl ChunkBody {
    /// 现成的对象。`encode` 编出来的要已经压过；走内存连接时用不着它。
    pub fn local(value: AnyPacket, encode: fn(&(dyn Any + Send + Sync)) -> Vec<u8>) -> ChunkBody {
        ChunkBody(Arc::new(Body { local: Some((value, encode)), bytes: OnceLock::new() }))
    }

    pub fn received(bytes: Bytes) -> ChunkBody {
        ChunkBody(Arc::new(Body { local: None, bytes: OnceLock::from(bytes) }))
    }

    /// 对面是同一个进程时，直接拿它的对象。
    pub fn value<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        self.0.local.as_ref()?.0.clone().downcast().ok()
    }

    /// 压过的字节。第一次要的时候编。
    pub fn bytes(&self) -> &Bytes {
        self.0.bytes.get_or_init(|| {
            let (value, encode) = self.0.local.as_ref().expect("没有对象的一定有字节");
            Bytes::from(encode(&**value))
        })
    }

    /// 字节编好了没有。
    pub fn is_encoded(&self) -> bool {
        self.0.bytes.get().is_some()
    }
}

impl std::fmt::Debug for ChunkBody {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "ChunkBody({:?} 字节)", self.0.bytes.get().map(|b| b.len()))
    }
}

/// 同一份，或者字节一样。
impl PartialEq for ChunkBody {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.bytes() == other.bytes()
    }
}

fn chunk_body() -> impl StreamCodec<Value = ChunkBody> {
    of(
        |o, v: &ChunkBody| bytes(MAX_CHUNK_BUFFER).encode(o, v.bytes()),
        |i| Ok(ChunkBody::received(bytes(MAX_CHUNK_BUFFER).decode(i)?)),
    )
}

game_packet! {
    /// 世界的高度，和方块状态、群系的名字表（`world::wire::Names::pack`，已经压过）。进游戏后在第一列之前发一次。
    /// 原版没有：两端的方块状态编号各排各的，靠它换算。
    "rust_mc:level_names" ClientboundLevelNames {
        min_y: i32 = VAR_INT,
        height: i32 = VAR_INT,
        names: Bytes = bytes(MAX_CHUNK_BUFFER),
    }
    size(p) { 16 + p.names.len() }
}

/// 还没编的一列大约多少字节：主世界平均十几 KB。
const TYPICAL_CHUNK: usize = 16 << 10;

game_packet! {
    /// 一整列的方块和群系。原版没有这个包：它的那个带光照，这里客户端自己算光照。
    "rust_mc:level_chunk" ClientboundLevelChunk {
        x: i32 = INT,
        z: i32 = INT,
        body: ChunkBody = chunk_body(),
    }
    size(p) { 16 + p.body.0.bytes.get().map_or(TYPICAL_CHUNK, |b| b.len()) }
}

game_packet! {
    /// 同一个进程里的玩家：区块数据的变化原样递过去（`Vec<world::chunks::Change>`）。只走内存连接，编不成字节。
    "rust_mc:level_changes" ClientboundLevelChanges {
        changes: ChunkBody = chunk_body(),
    }
}

game_packet! {
    /// 一列里变了的方块实体；列刚到时是这一列全部的（内容见 `server::sync::block_entity`）。原版放在整列的包里，之后
    /// 一个一个发（`ClientboundBlockEntityData`）；这里整列编好的字节存着反复用，它变得勤，所以分开。
    "rust_mc:block_entities" ClientboundBlockEntities {
        x: i32 = INT,
        z: i32 = INT,
        body: ChunkBody = chunk_body(),
    }
    size(p) { 16 + p.body.0.bytes.get().map_or(TYPICAL_CHUNK, |b| b.len()) }
}

game_packet! {
    /// 一列里和生成结果不同的格子，加整列的哈希（`world::wire::Delta`）。只发给回过 `level_generator_ready` 的
    /// （openspec 变更 gen-delta）。
    "rust_mc:level_chunk_delta" ClientboundLevelChunkDelta {
        x: i32 = INT,
        z: i32 = INT,
        body: ChunkBody = chunk_body(),
    }
    size(p) { 16 + p.body.0.bytes.get().map_or(32, |b| b.len()) }
}

game_packet! {
    /// 自己生成的这一列和服务器的不一样，要整列。
    "rust_mc:level_chunk_wanted" ServerboundLevelChunkWanted {
        pos: ChunkPos = CHUNK_POS,
    }
}

game_packet! {
    /// 客户端的地形换上了，要画到多远（区块数）；改了再说一次（openspec 变更 remote-far）。
    "rust_mc:level_far" ServerboundLevelFar {
        distance: i32 = VAR_INT,
    }
}

game_packet! {
    /// 没给他看过的几列里，和生成结果不同的格子（`world::wire::encode_far`）。
    "rust_mc:level_far_edits" ClientboundLevelFarEdits {
        body: ChunkBody = chunk_body(),
    }
    size(p) { 16 + p.body.0.bytes.get().map_or(32, |b| b.len()) }
}

game_packet! {
    /// 没有这份地形，要几块粗的地面和颜色（`world::wire::encode_ask`，openspec 变更 remote-sketch）。
    "rust_mc:level_sketch_wanted" ServerboundLevelSketchWanted {
        pieces: Bytes = bytes(1024),
    }
}

game_packet! {
    /// 粗的地面和颜色（`world::wire::encode_sketch`）。没要也会来：给过的那一块又改了。
    "rust_mc:level_sketch" ClientboundLevelSketch {
        body: ChunkBody = chunk_body(),
    }
    size(p) { 16 + p.body.0.bytes.get().map_or(32, |b| b.len()) }
}

/// 生成器的设置最长多少个字符。
const MAX_GENERATOR: usize = 32767;

game_packet! {
    /// 世界的种子和生成器。服务器愿意给、客户端算得出来时才有，和区块不分先后（openspec 变更 gen-handshake）。
    "rust_mc:level_generator" ClientboundLevelGenerator {
        /// 见 `server::world::recipe::Here::fingerprint`。
        fingerprint: Bytes = bytes(16),
        seed: i64 = LONG,
        /// 预设、维度类型和生成器的设置，json，和存档 `world.json` 的 `generator` 一样。
        generator: String = string_utf8(MAX_GENERATOR),
    }
    size(p) { 32 + p.generator.len() }
}

game_packet! {
    /// 客户端收到 `level_generator` 以后有结果了。
    "rust_mc:level_generator_ready" ServerboundLevelGeneratorReady {
        /// 指纹一样，地形也建好了；false = 建不了，别等（openspec 变更 share-seed-default）。
        built: bool = BOOL,
    }
}

fn sequence() -> impl StreamCodec<Value = u64> {
    of(
        |o, v: &u64| {
            o.write_var_long(*v as i64);
            Ok(())
        },
        |i| Ok(i.read_var_long()? as u64),
    )
}

game_packet! {
    /// 一批整列的开头。
    "minecraft:chunk_batch_start" ClientboundChunkBatchStart {
        /// 原版没有：这一批里的列已经含着发给这个玩家的前几条方块改动（`block_update` 和 `section_blocks_update`）。
        /// 改动走另一条通道，客户端靠它分得清哪个新。
        seq: u64 = sequence(),
    }
}

game_packet! {
    /// 一批整列发完了，里面有几列。
    "minecraft:chunk_batch_finished" ClientboundChunkBatchFinished {
        batch_size: i32 = VAR_INT,
    }
}

game_packet! {
    /// 客户端收完了一批，报上每刻吃得下几列。
    "minecraft:chunk_batch_received" ServerboundChunkBatchReceived {
        desired_chunks_per_tick: f32 = FLOAT,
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
        .add::<ClientboundLevelNames>(CHUNK.precompressed())
        .add::<ClientboundLevelChunk>(CHUNK.precompressed())
        .add::<ClientboundLevelChanges>(CHUNK)
        .add::<ClientboundBlockEntities>(CHUNK.compress())
        .add::<ClientboundChunkBatchStart>(CHUNK)
        .add::<ClientboundChunkBatchFinished>(CHUNK)
        .add::<ClientboundForgetLevelChunk>(CHUNK)
        .add::<ClientboundSetChunkCacheCenter>(CHUNK)
        .add::<ClientboundSetChunkCacheRadius>(CHUNK)
        .add::<ClientboundLevelGenerator>(CHUNK)
        .add::<ClientboundLevelChunkDelta>(CHUNK.precompressed())
        .add::<ClientboundLevelFarEdits>(CHUNK.precompressed())
        .add::<ClientboundLevelSketch>(CHUNK.precompressed())
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundChunkBatchReceived>(CHUNK)
        .add::<ServerboundLevelGeneratorReady>(CHUNK)
        .add::<ServerboundLevelChunkWanted>(CHUNK)
        .add::<ServerboundLevelFar>(CHUNK)
        .add::<ServerboundLevelSketchWanted>(CHUNK)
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
        s2c(ClientboundLevelChunk { x: -3, z: 1_875_000, body: ChunkBody::received(Bytes::from_static(b"\x05\x00\x00\x00chunk")) }),
        s2c(ClientboundLevelNames { min_y: -64, height: 384, names: Bytes::from_static(b"\x05\x00\x00\x00names") }),
        s2c(ClientboundLevelChanges { changes: ChunkBody::received(Bytes::new()) }),
        s2c(ClientboundBlockEntities { x: 7, z: -8, body: ChunkBody::received(Bytes::from_static(b"entities")) }),
        s2c(ClientboundChunkBatchStart { seq: 1 << 40 }),
        s2c(ClientboundChunkBatchFinished { batch_size: 9 }),
        c2s(ServerboundChunkBatchReceived { desired_chunks_per_tick: 3.5 }),
        s2c(ClientboundForgetLevelChunk { pos: [-1, 2] }),
        s2c(ClientboundSetChunkCacheCenter { x: -100, z: 100 }),
        s2c(ClientboundSetChunkCacheRadius { radius: 12 }),
        s2c(ClientboundLevelGenerator { fingerprint: Bytes::from_static(b"0123456789abcdef"), seed: i64::MIN, generator: "{\"type\":\"minecraft:noise\"}".into() }),
        c2s(ServerboundLevelGeneratorReady { built: true }),
        s2c(ClientboundLevelChunkDelta { x: 5, z: -6, body: ChunkBody::received(Bytes::from_static(b"\x05\x00\x00\x00delta")) }),
        c2s(ServerboundLevelChunkWanted { pos: [5, -6] }),
        c2s(ServerboundLevelFar { distance: 512 }),
        s2c(ClientboundLevelFarEdits { body: ChunkBody::received(Bytes::from_static(b"\x03\x00\x00\x00far")) }),
        c2s(ServerboundLevelSketchWanted { pieces: Bytes::from_static(b"\x01\x02\x00\x00\x00\x01\xff\xff\xff\xfe") }),
        s2c(ClientboundLevelSketch { body: ChunkBody::received(Bytes::from_static(b"\x06\x00\x00\x00sketch")) }),
    ]
}
