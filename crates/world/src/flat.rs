//! 超平坦（照 26.3 `FlatLevelSource`、`FlatLevelGeneratorSettings`）：从世界最低一层往上，一层一层铺设置里写的方块。
//!
//! 设置的形状照 `data/minecraft/worldgen/world_preset/flat.json` 的主世界，`layers` 从下往上写。
//! 只认 `layers`：群系一律是平原，村庄和要塞（`structure_overrides`）还没有接。
//!
//! 设置里没有 `settings` 的是换成原版的层以前建的世界，照旧是厚平地（见 terrain_gen.rs）。

use crate::generator::{ChunkGenerator, GeneratorContext, Registry};
use crate::section::Section;
use crate::terrain_gen::Ground;
use crate::{AIR, BlockId, Column, LevelHeight, reg};
use serde_json::{Value, json};
use std::sync::Arc;

/// 默认的层（`FlatLevelGeneratorSettings.getDefault`）：1 层基岩、2 层泥土、1 层草方块。
pub fn default_settings() -> Value {
    json!({ "settings": {
        "biome": "minecraft:plains",
        "features": false,
        "lakes": false,
        "layers": [
            { "block": "minecraft:bedrock", "height": 1 },
            { "block": "minecraft:dirt", "height": 2 },
            { "block": "minecraft:grass_block", "height": 1 }
        ],
        "structure_overrides": ["minecraft:strongholds", "minecraft:villages"]
    } })
}

/// `FlatLayerInfo`：一种方块铺几层。
struct Layer {
    block: String,
    height: u32,
}

/// 设置里的 `layers`。
fn layers_of(settings: &Value) -> Result<Vec<Layer>, String> {
    let list = settings.get("layers").and_then(Value::as_array).ok_or("超平坦的设置不对：没有 layers")?;
    let one = |l: &Value| Some(Layer { block: l.get("block")?.as_str()?.to_owned(), height: l.get("height")?.as_u64()?.try_into().ok()? });
    list.iter().map(|l| one(l).ok_or_else(|| format!("超平坦的设置不对：这一层要写 block 和 height：{l}"))).collect()
}

/// 数据包解码时先检查层列表，能否生成（高度、方块注册）另判。
pub fn validate_layers(settings: &Value) -> Result<(), String> {
    layers_of(settings).map(|_| ()).map_err(|e| format!("layers：{e}"))
}

/// 每一列都一样，共用一份。
struct Flat {
    column: Arc<Column>,
    ground: Ground,
}

/// 按设置造。层数加起来超过世界高度、方块名不认识时报错。
pub(crate) fn factory(c: &GeneratorContext, _: &Registry) -> Result<Box<dyn ChunkGenerator>, String> {
    let Some(s) = c.settings.get("settings") else { return crate::terrain_gen::thick_factory(c) };
    let layers = expand(&layers_of(s)?, c.dimension.height)?;
    Ok(Box::new(Flat { column: Arc::new(column(&layers, c.dimension.height)), ground: ground(&layers, c.dimension.height.min_y()) }))
}

/// 从下往上每一层的方块（`FlatLevelGeneratorSettings.updateLayers`）。
fn expand(layers: &[Layer], height: LevelHeight) -> Result<Vec<BlockId>, String> {
    let total: u64 = layers.iter().map(|l| l.height as u64).sum();
    if total > height.height() as u64 {
        return Err(format!("超平坦一共 {total} 层，比世界的 {} 层还高", height.height()));
    }
    let mut out = Vec::with_capacity(total as usize);
    for l in layers {
        let id = reg().default_of(l.block.strip_prefix("minecraft:").unwrap_or(&l.block)).ok_or_else(|| format!("超平坦的层里有不认识的方块 {}", l.block))?;
        out.extend(std::iter::repeat_n(id, l.height as usize));
    }
    Ok(out)
}

fn column(layers: &[BlockId], height: LevelHeight) -> Column {
    let mut col = Column::with_height(height);
    for (section, blocks) in col.sections.iter_mut().zip(layers.chunks(16)) {
        if blocks.iter().any(|b| *b != AIR) {
            *section = Some(Arc::new(Section::from_fn(|i| blocks.get(i >> 8).copied().unwrap_or(AIR))));
        }
    }
    col
}

/// 远景和地图用的地面：最高的一层不是空气的方块。
fn ground(layers: &[BlockId], min_y: i32) -> Ground {
    let top = layers.iter().rposition(|b| *b != AIR);
    let at = |i: usize| layers.get(i).copied().unwrap_or(AIR);
    let id = top.map_or(AIR, at);
    let fill = top.filter(|t| *t > 0).map_or(id, |t| at(t - 1));
    // 没有水面：低过世界的最低一层
    Ground { top: min_y + top.map_or(-1, |t| t as i32), id, fill, water: min_y - 1, cover: 0, sea: false }
}

impl ChunkGenerator for Flat {
    fn column(&self, _cx: i32, _cz: i32, _open: u128) -> Option<Arc<Column>> {
        Some(self.column.clone())
    }

    fn grounds(&self, _x0: i32, _z0: i32, _step: i32, n: usize) -> Option<Vec<Ground>> {
        Some(vec![self.ground; n * n])
    }

    /// `ChunkGenerator.getOrigin` 的默认值。
    fn origin(&self) -> Option<(i32, i32)> {
        Some((0, 0))
    }
}
