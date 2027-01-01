//! 写死在代码里的结构：沉船（`ShipwreckStructure`、`ShipwreckPieces`）和埋藏的宝藏（`BuriedTreasureStructure`）。
//! 起点在这里算；真正的高度要看改过地表的地形，放的时候才定，由调用方给地形。
//! 设计见 openspec 变更 vanilla-structures，design.md D2、D3。

use crate::geom::{BlockPos, BoundingBox, ChunkPos, Rotation};
use crate::json::*;
use crate::nbt::Tag;
use crate::random::LegacyRandom;
use crate::registry::{Loader, StructureData};
use crate::structure::{GENERATION_STEPS, JigsawStructure, StructureSpawnOverride, StructureStart, TerrainAdjustment};
use crate::template::{StructureBlockInfo, StructureTemplate};
use crate::{Heightmap, Terrain};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// `ShipwreckPieces.STRUCTURE_LOCATION_BEACHED`，次序就是抽签的次序。
const BEACHED: [&str; 11] = [
    "minecraft:shipwreck/with_mast",
    "minecraft:shipwreck/sideways_full",
    "minecraft:shipwreck/sideways_fronthalf",
    "minecraft:shipwreck/sideways_backhalf",
    "minecraft:shipwreck/rightsideup_full",
    "minecraft:shipwreck/rightsideup_fronthalf",
    "minecraft:shipwreck/rightsideup_backhalf",
    "minecraft:shipwreck/with_mast_degraded",
    "minecraft:shipwreck/rightsideup_full_degraded",
    "minecraft:shipwreck/rightsideup_fronthalf_degraded",
    "minecraft:shipwreck/rightsideup_backhalf_degraded",
];

/// `ShipwreckPieces.STRUCTURE_LOCATION_OCEAN`。
const OCEAN: [&str; 20] = [
    "minecraft:shipwreck/with_mast",
    "minecraft:shipwreck/upsidedown_full",
    "minecraft:shipwreck/upsidedown_fronthalf",
    "minecraft:shipwreck/upsidedown_backhalf",
    "minecraft:shipwreck/sideways_full",
    "minecraft:shipwreck/sideways_fronthalf",
    "minecraft:shipwreck/sideways_backhalf",
    "minecraft:shipwreck/rightsideup_full",
    "minecraft:shipwreck/rightsideup_fronthalf",
    "minecraft:shipwreck/rightsideup_backhalf",
    "minecraft:shipwreck/with_mast_degraded",
    "minecraft:shipwreck/upsidedown_full_degraded",
    "minecraft:shipwreck/upsidedown_fronthalf_degraded",
    "minecraft:shipwreck/upsidedown_backhalf_degraded",
    "minecraft:shipwreck/sideways_full_degraded",
    "minecraft:shipwreck/sideways_fronthalf_degraded",
    "minecraft:shipwreck/sideways_backhalf_degraded",
    "minecraft:shipwreck/rightsideup_full_degraded",
    "minecraft:shipwreck/rightsideup_fronthalf_degraded",
    "minecraft:shipwreck/rightsideup_backhalf_degraded",
];

/// `ShipwreckPieces.MARKERS_TO_LOOT`。
const MARKERS: [(&str, &str); 3] = [
    ("map_chest", "minecraft:chests/shipwreck_map"),
    ("treasure_chest", "minecraft:chests/shipwreck_treasure"),
    ("supply_chest", "minecraft:chests/shipwreck_supply"),
];

/// 船绕着它转（`ShipwreckPieces.PIVOT`）。
const PIVOT: BlockPos = BlockPos { x: 4, y: 0, z: 15 };

/// 起点里片的 y，放的时候才换成真的。
const START_Y: i32 = 90;

/// 认识的种类。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodedKind {
    Shipwreck { beached: bool },
    BuriedTreasure,
}

#[derive(Debug)]
pub struct CodedStructure {
    pub id: Arc<str>,
    pub biomes: HashSet<Arc<str>>,
    /// 在哪个生成阶段放，[`GENERATION_STEPS`] 的下标。
    pub step: u8,
    pub spawn_overrides: Vec<StructureSpawnOverride>,
    pub kind: CodedKind,
}

impl CodedStructure {
    /// 不认识的种类给 `None`。
    pub(crate) fn parse(name: &str, v: &Value, loader: &Loader) -> R<Option<CodedStructure>> {
        let kind = match kind(v, "type")?.as_str() {
            "shipwreck" => CodedKind::Shipwreck { beached: field(v, "is_beached")?.as_bool().ok_or("is_beached 不是真假值")? },
            "buried_treasure" => CodedKind::BuriedTreasure,
            _ => return Ok(None),
        };
        let step = text(field(v, "step")?)?;
        Ok(Some(CodedStructure {
            id: name.into(),
            biomes: loader.tags.biome_set(field(v, "biomes")?)?,
            step: GENERATION_STEPS.iter().position(|s| *s == step).ok_or_else(|| format!("没有生成阶段 {step}"))? as u8,
            spawn_overrides: StructureSpawnOverride::parse_all(field(v, "spawn_overrides")?)?,
            kind,
        }))
    }

    /// 起点处的群系行不行（`Structure.onTopOfChunkCenter`）。
    fn check(&self, terrain: &dyn Terrain, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> bool {
        let heightmap = if self.kind == (CodedKind::Shipwreck { beached: true }) { Heightmap::WorldSurfaceWg } else { Heightmap::OceanFloorWg };
        let (x, z) = (chunk.x * 16 + 8, chunk.z * 16 + 8);
        let y = terrain.first_free_height(x, z, heightmap) - 1;
        valid_biome(terrain.biome(x >> 2, y >> 2, z >> 2))
    }

    fn generate(&self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> Option<StructureStart> {
        if !self.check(terrain, chunk, valid_biome) {
            return None;
        }
        let corner = BlockPos::new(chunk.x * 16, START_Y, chunk.z * 16);
        let (bounding_box, piece) = match self.kind {
            CodedKind::Shipwreck { beached } => {
                let mut random = LegacyRandom::large_feature(seed, chunk.x, chunk.z);
                let rotation = Rotation::ALL[random.next_int_bound(4) as usize];
                let list: &[&'static str] = if beached { &BEACHED } else { &OCEAN };
                let ship = ShipPiece { template: list[random.next_int_bound(list.len() as i32) as usize], corner, rotation, beached };
                (ship.bounding_box(data, START_Y), CodedPiece::Ship(ship))
            }
            CodedKind::BuriedTreasure => {
                let at = corner.offset(9, 0, 9);
                (BoundingBox::from_corners(at, at), CodedPiece::Treasure { x: at.x, z: at.z })
            }
        };
        Some(StructureStart { structure: self.id.clone(), pieces: Vec::new(), coded: Some(piece), bounding_box, chunk, terrain_adaptation: TerrainAdjustment::None })
    }
}

/// 写死的结构的那一片。
#[derive(Clone, PartialEq, Debug)]
pub enum CodedPiece {
    Ship(ShipPiece),
    /// 箱子在这一列，多深看地形。
    Treasure { x: i32, z: i32 },
}

/// 一条沉船（`ShipwreckPiece`）。
#[derive(Clone, PartialEq, Debug)]
pub struct ShipPiece {
    pub template: &'static str,
    /// 没转的时候模板的西北角，就是起点区块的角；y 没有意义。
    pub corner: BlockPos,
    pub rotation: Rotation,
    pub beached: bool,
}

/// 定了高度的船要放的东西，世界坐标。
#[derive(Default, Debug)]
pub struct ShipBlocks {
    /// 照模板的次序，状态转好了；没有空气和结构方块。
    pub blocks: Vec<StructureBlockInfo>,
    /// 写了记号的地方 → 要写上战利品表的容器在哪（记号下面一格）、哪张表。
    pub loot: Vec<(BlockPos, &'static str)>,
    /// 记号处理完再写拼图方块的最终状态，不随模板转。
    pub final_states: Vec<(BlockPos, crate::BlockState)>,
    pub entities: Vec<crate::StructureEntityInfo>,
}

impl ShipPiece {
    fn template<'a>(&self, data: &'a StructureData) -> Option<&'a StructureTemplate> {
        data.template(self.template)
    }

    /// 模板坐标 (0, 0, 0) 转了以后在哪：先转再加上它，就是绕 [`PIVOT`] 转（`StructureTemplate.transform`）。
    fn origin(&self, y: i32) -> BlockPos {
        BlockPos { y, ..self.corner }.add(PIVOT).sub(PIVOT.rotate(self.rotation))
    }

    pub fn bounding_box(&self, data: &StructureData, y: i32) -> BoundingBox {
        // 读不了的模板照原版的空模板算，那时一个方块也不放
        self.template(data).map_or_else(|| StructureTemplate::default().bounding_box(self.origin(y), self.rotation), |t| t.bounding_box(self.origin(y), self.rotation))
    }

    /// 船底的 y（`ShipwreckPiece.postProcess`）。看的是没转的那块地方：海里的取平均，搁浅的取最低的再往下埋一点。
    /// `surface(高度图, x, z)` 是第一个空格的 y，`sink` 是 `nextInt(3)`，只有搁浅的抽。
    ///
    /// 官方的船最长 28 格。数据包换成长或高超过 32 格的，原版改在算起点时取四个角的高度，这里仍然照这个算。
    pub fn floor(&self, data: &StructureData, end_y: i32, surface: impl Fn(Heightmap, i32, i32) -> i32, sink: impl FnOnce() -> i32) -> i32 {
        let heightmap = if self.beached { Heightmap::WorldSurfaceWg } else { Heightmap::OceanFloorWg };
        let size = self.template(data).map_or(BlockPos::ZERO, |t| t.size);
        // 数据包可以把尺寸写得很大。只取世界生成区域内的列，和放方块的范围一致。
        let (width, depth) = (size.x.min(32), size.z.min(32));
        let heights = || (0..depth).flat_map(move |z| (0..width).map(move |x| (x, z))).map(|(x, z)| surface(heightmap, self.corner.x + x, self.corner.z + z));
        if self.beached {
            heights().min().unwrap_or(end_y) - size.y / 2 - sink()
        } else if width == 0 || depth == 0 {
            surface(heightmap, self.corner.x, self.corner.z)
        } else {
            heights().sum::<i32>() / (width * depth)
        }
    }

    pub fn blocks(&self, data: &StructureData, y: i32) -> ShipBlocks {
        let mut out = ShipBlocks::default();
        // 调色板照模板的位置挑，不是转了以后的
        let position = BlockPos { y, ..self.corner };
        let Some((template, palette)) = self.template(data).and_then(|t| Some((t, t.palette_at(position)?))) else { return out };
        let (table, origin) = (data.blocks(), self.origin(y));
        out.entities.extend(template.entities.iter().filter_map(|e| crate::structure::place_entity(e, origin, self.rotation, None)));
        for b in &template.palettes[palette] {
            let pos = b.pos.rotate(self.rotation).add(origin);
            match table.block_name(table.block_of(b.state)) {
                "minecraft:air" => {}
                "minecraft:structure_block" => {
                    let text = |name: &str| b.nbt.as_ref().and_then(|n| n.get(name)).and_then(Tag::as_str);
                    if text("mode") == Some("DATA")
                        && let Some((_, loot)) = MARKERS.iter().find(|(m, _)| text("metadata") == Some(m))
                    {
                        out.loot.push((pos.offset(0, -1, 0), loot));
                    }
                }
                "minecraft:jigsaw" if b.nbt.is_some() => {
                    let text = b.nbt.as_ref().and_then(|n| n.get("final_state")).and_then(Tag::as_str).unwrap_or("minecraft:air");
                    out.final_states.push((pos, table.parse(text).unwrap_or_else(|_| table.air())));
                    out.blocks.push(StructureBlockInfo { pos, state: table.rotate(b.state, self.rotation), nbt: b.nbt.clone() });
                }
                _ => out.blocks.push(StructureBlockInfo { pos, state: table.rotate(b.state, self.rotation), nbt: b.nbt.clone() }),
            }
        }
        out
    }
}

/// 生成得了的结构，两种一起用时走这里。
#[derive(Clone, Copy)]
pub enum StructureKind<'a> {
    Jigsaw(&'a JigsawStructure),
    Coded(&'a CodedStructure),
}

impl<'a> StructureKind<'a> {
    pub fn biomes(self) -> &'a HashSet<Arc<str>> {
        match self {
            StructureKind::Jigsaw(s) => &s.biomes,
            StructureKind::Coded(s) => &s.biomes,
        }
    }

    /// 生成阶段，[`GENERATION_STEPS`] 的下标。
    pub fn step(self) -> u8 {
        match self {
            StructureKind::Jigsaw(s) => s.step,
            StructureKind::Coded(s) => s.step,
        }
    }

    pub fn spawn_overrides(self) -> &'a [StructureSpawnOverride] {
        match self {
            StructureKind::Jigsaw(s) => &s.spawn_overrides,
            StructureKind::Coded(s) => &s.spawn_overrides,
        }
    }

    /// [`Self::generate`] 在这里生成得出来没有，不拼片。
    pub fn check(self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> bool {
        match self {
            StructureKind::Jigsaw(s) => s.check(data, terrain, seed, chunk, valid_biome),
            StructureKind::Coded(s) => s.check(terrain, chunk, valid_biome),
        }
    }

    /// 在一个区块生成；生成不出来时 `None`。`valid_biome` 判断起点处的群系，一般是 `|b| self.biomes().contains(b)`。
    pub fn generate(self, data: &StructureData, terrain: &dyn Terrain, seed: i64, chunk: ChunkPos, valid_biome: &dyn Fn(&str) -> bool) -> Option<StructureStart> {
        match self {
            StructureKind::Jigsaw(s) => s.generate(data, terrain, seed, chunk, valid_biome),
            StructureKind::Coded(s) => s.generate(data, terrain, seed, chunk, valid_biome),
        }
    }
}
