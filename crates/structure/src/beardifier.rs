//! 结构改地形的密度（`Beardifier`）。只有函数，还没接到地形上。

use crate::geom::{BlockPos, BoundingBox, ChunkPos};
use crate::pool::Projection;
use crate::structure::{JigsawJunction, StructureStart, TerrainAdjustment};
use std::sync::LazyLock;

/// 一片硬性投影的片。
#[derive(Clone, Debug)]
pub struct Rigid {
    pub bounding_box: BoundingBox,
    pub terrain_adjustment: TerrainAdjustment,
    pub ground_level_delta: i32,
}

pub struct Beardifier {
    pieces: Vec<Rigid>,
    junctions: Vec<JigsawJunction>,
    /// 这个范围以外都是 0；`None` 是哪里都是 0。
    affected_box: Option<BoundingBox>,
}

const RADIUS: i32 = 12;
const SIZE: i32 = 24;

/// 以 e 为底的钟形衰减，按 [z][x][y] 排。
static KERNEL: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let mut out = Vec::with_capacity((SIZE * SIZE * SIZE) as usize);
    for z in 0..SIZE {
        for x in 0..SIZE {
            for y in 0..SIZE {
                let (dx, dy, dz) = ((x - RADIUS) as f64, (y - RADIUS) as f64 + 0.5, (z - RADIUS) as f64);
                out.push(libm::pow(std::f64::consts::E, -(dx * dx + dy * dy + dz * dz) / 16.0) as f32);
            }
        }
    }
    out
});

impl Beardifier {
    pub fn new(pieces: Vec<Rigid>, junctions: Vec<JigsawJunction>, affected_box: Option<BoundingBox>) -> Beardifier {
        Beardifier { pieces, junctions, affected_box }
    }

    /// `starts` 是影响这个区块的全部结构（`forStructuresInChunk`）。
    pub fn for_structures_in_chunk(starts: &[&StructureStart], chunk: ChunkPos) -> Beardifier {
        let (x0, z0) = (chunk.x << 4, chunk.z << 4);
        let near = BoundingBox::new(x0 - RADIUS, i32::MIN, z0 - RADIUS, x0 + 15 + RADIUS, i32::MAX, z0 + 15 + RADIUS);
        let mut out = Beardifier { pieces: Vec::new(), junctions: Vec::new(), affected_box: None };
        for start in starts.iter().filter(|s| s.terrain_adaptation != TerrainAdjustment::None) {
            for piece in start.pieces.iter().filter(|p| p.bounding_box.intersects(&near)) {
                if piece.element.projection() == Projection::Rigid {
                    out.include(piece.bounding_box);
                    out.pieces.push(Rigid { bounding_box: piece.bounding_box, terrain_adjustment: start.terrain_adaptation, ground_level_delta: piece.ground_level_delta });
                }
                for j in &piece.junctions {
                    // 接口这里两头都不含，和片的判断不一样
                    if j.source_x > near.min.x && j.source_x < near.max.x && j.source_z > near.min.z && j.source_z < near.max.z {
                        let p = BlockPos::new(j.source_x, j.source_ground_y, j.source_z);
                        out.include(BoundingBox { min: p, max: p });
                        out.junctions.push(j.clone());
                    }
                }
            }
        }
        out.affected_box = out.affected_box.map(|b| b.inflated_by(SIZE));
        out
    }

    fn include(&mut self, b: BoundingBox) {
        self.affected_box = Some(self.affected_box.map_or(b, |a| a.union(&b)));
    }

    /// 这个范围以外都是 0。
    pub fn affected_box(&self) -> Option<BoundingBox> {
        self.affected_box
    }

    /// 一个方块位置的密度贡献。
    pub fn sample(&self, x: i32, y: i32, z: i32) -> f32 {
        if !self.affected_box.is_some_and(|b| b.contains(BlockPos::new(x, y, z))) {
            return 0.0;
        }
        let mut sum = 0.0f32;
        for p in &self.pieces {
            let b = &p.bounding_box;
            let outside = |v: i32, min: i32, max: i32| (min - v).max(v - max).max(0);
            let (dx, dz) = (outside(x, b.min.x, b.max.x), outside(z, b.min.z, b.max.z));
            let ground = b.min.y + p.ground_level_delta;
            let to_ground = y - ground;
            sum += match p.terrain_adjustment {
                TerrainAdjustment::None => 0.0,
                TerrainAdjustment::Bury => bury(dx as f32, to_ground as f32 / 2.0, dz as f32),
                TerrainAdjustment::BeardThin => beard(dx, to_ground, dz, to_ground) * 0.8,
                TerrainAdjustment::BeardBox => beard(dx, outside(y, ground, b.max.y), dz, to_ground) * 0.8,
                TerrainAdjustment::Encapsulate => bury(dx as f32 / 2.0, outside(y, b.min.y, b.max.y) as f32 / 2.0, dz as f32 / 2.0) * 0.8,
            };
        }
        for j in &self.junctions {
            let dy = y - j.source_ground_y;
            sum += beard(x - j.source_x, dy, z - j.source_z, dy) * 0.4;
        }
        sum
    }
}

fn length_squared(x: f32, y: f32, z: f32) -> f32 {
    x * x + y * y + z * z
}

fn bury(dx: f32, dy: f32, dz: f32) -> f32 {
    let d = length_squared(dx, dy, dz);
    if d >= 36.0 { 0.0 } else { 1.0 - d.sqrt() / 6.0 }
}

fn beard(dx: i32, dy: i32, dz: i32, to_ground: i32) -> f32 {
    let (xi, yi, zi) = (dx + RADIUS, dy + RADIUS, dz + RADIUS);
    if ![xi, yi, zi].iter().all(|i| (0..SIZE).contains(i)) {
        return 0.0;
    }
    let dy = to_ground as f32 + 0.5;
    let d = length_squared(dx as f32, dy, dz as f32);
    let value = -dy * fast_inv_sqrt((d / 2.0) as f64) as f32 / 2.0;
    value * KERNEL[(zi * SIZE * SIZE + xi * SIZE + yi) as usize]
}

/// `Mth.fastInvSqrt`：近似值，换成精确的开方结果就对不上了。
fn fast_inv_sqrt(x: f64) -> f64 {
    let half = 0.5 * x;
    let y = f64::from_bits((6910469410427058090i64 - (x.to_bits() as i64 >> 1)) as u64);
    y * (1.5 - half * y * y)
}
