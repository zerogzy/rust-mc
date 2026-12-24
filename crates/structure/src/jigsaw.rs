//! 拼接（`JigsawPlacement`）：从中心片开始，一个接口一个接口地往外接。
//! 取随机数的次序和原版逐次相同，挪动任何一行都要重跑和导出数据的对照。

use crate::geom::{BlockPos, BoundingBox, Rotation};
use crate::pool::{Projection, StructurePoolElement, StructureTemplatePool};
use crate::random::LegacyRandom;
use crate::registry::StructureData;
use crate::structure::{JigsawStructure, PoolElementStructurePiece};
use crate::template::JigsawBlockInfo;
use crate::{Heightmap, Terrain};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;

/// 一个接口接上以后留下的记录，`Beardifier` 按它改地形（`JigsawJunction`）。
#[derive(Clone, PartialEq, Debug)]
pub struct JigsawJunction {
    pub source_x: i32,
    pub source_ground_y: i32,
    pub source_z: i32,
    pub delta_y: i32,
    pub dest_projection: Projection,
}

/// 单个元素的地面高差，原版写死是 1（`StructurePoolElement.getGroundLevelDelta`）。
const GROUND_LEVEL_DELTA: i32 = 1;

/// 空闲空间：一个外框，减去已经占了的盒子（design.md D5）。
struct Free {
    /// 两头都含；`None` 是上下界反过来了，什么都放不下。
    bounds: Option<BoundingBox>,
    taken: Vec<BoundingBox>,
}

impl Free {
    /// 原版把目标盒内缩 0.25 再比，所以挨着不算碰；整数坐标下就是"整个在外框里、和占了的都不相交"。
    fn fits(&self, b: &BoundingBox) -> bool {
        self.bounds.is_some_and(|o| o.contains(b.min) && o.contains(b.max)) && !self.taken.iter().any(|t| t.intersects(b))
    }
}

/// `SequencedPriorityIterator`：先出优先级高的，同级先进先出。
struct Placing {
    queues: BTreeMap<i32, VecDeque<PieceState>>,
    highest: Option<i32>,
}

struct PieceState {
    piece: usize,
    free: usize,
    depth: i32,
}

impl Placing {
    fn add(&mut self, state: PieceState, priority: i32) {
        self.queues.entry(priority).or_default().push_back(state);
        self.highest = Some(self.highest.map_or(priority, |h| h.max(priority)));
    }
    fn next(&mut self) -> Option<PieceState> {
        let top = self.highest?;
        let queue = self.queues.get_mut(&top)?;
        let state = queue.pop_front();
        if queue.is_empty() {
            self.queues.remove(&top);
            // 原版找下一级时从 int 的最小值往上比，正好等于最小值的那一级再也轮不到
            self.highest = self.queues.keys().next_back().copied().filter(|p| *p != i32::MIN);
        }
        state
    }
}

/// 中心片定下来了，还没往外接（`GenerationStub`）。
pub(crate) struct Stub {
    /// 按它的群系判断结构能不能在这里。
    pub position: BlockPos,
    center: PoolElementStructurePiece,
    random: LegacyRandom,
}

pub(crate) struct Placement<'a> {
    pub data: &'a StructureData,
    pub terrain: &'a dyn Terrain,
    pub structure: &'a JigsawStructure,
    pub aliases: HashMap<&'a str, &'a str>,
}

impl<'a> Placement<'a> {
    fn pool(&self, name: &str) -> Option<&'a StructureTemplatePool> {
        let name = self.aliases.get(name).copied().unwrap_or(name);
        self.data.pool_index.get(name).map(|i| &self.data.pools[*i])
    }

    /// `addPieces` 的前半：挑中心片、定高度。
    pub fn start(&self, position: BlockPos, mut random: LegacyRandom, valid_biome: &dyn Fn(&str) -> bool) -> Option<Stub> {
        let s = self.structure;
        let rotation = Rotation::get_random(&mut random);
        let pool = s.start_pool_name.as_deref().and_then(|n| self.pool(n)).unwrap_or(&self.data.pools[s.start_pool]);
        let element = pool.random_element(&mut random).filter(|e| !e.is_empty())?.clone();
        let anchor = match &s.start_jigsaw_name {
            Some(name) => {
                let mut jigsaws = Vec::new();
                element.shuffled_jigsaws(self.data, position, rotation, &mut random, &mut jigsaws);
                jigsaws.iter().find(|j| j.name.as_deref() == Some(name))?.pos
            }
            None => BlockPos::ZERO,
        };
        let placed = position.sub(anchor);
        let bounds = element.bounding_box(self.data, placed, rotation);
        let center_x = (bounds.max.x + bounds.min.x) / 2;
        let center_z = (bounds.max.z + bounds.min.z) / 2;
        let (min_y, max_y) = (self.terrain.min_y(), self.terrain.min_y() + self.terrain.height() - 1);
        let bottom = match s.project_start_to_heightmap {
            None => placed.y,
            Some(heightmap) => {
                // 这一列从上到下没有一个行的群系，就不用往下算了
                if !(min_y >> 2..=max_y >> 2).any(|y| valid_biome(self.terrain.biome(center_x >> 2, y, center_z >> 2))) {
                    return None;
                }
                position.y + self.terrain.first_free_height(center_x, center_z, heightmap)
            }
        };
        let mut center = PoolElementStructurePiece::new(element, placed, GROUND_LEVEL_DELTA, rotation, bounds, s.liquid_settings);
        let up = bottom - (bounds.min.y + GROUND_LEVEL_DELTA);
        center.position.y += up;
        center.bounding_box = bounds.moved(0, up, 0);
        let padding = s.dimension_padding;
        if padding != (0, 0) && (center.bounding_box.min.y < min_y.saturating_add(padding.0) || center.bounding_box.max.y > max_y.saturating_sub(padding.1)) {
            return None;
        }
        Some(Stub { position: BlockPos::new(center_x, bottom + anchor.y, center_z), center, random })
    }

    /// `addPieces` 的后半：往外接，返回全部片。深度是 0 时照原版一片都没有。
    pub fn finish(&self, stub: Stub) -> Vec<PoolElementStructurePiece> {
        let Stub { position: c, center, random } = stub;
        let max_depth = self.structure.max_depth;
        if max_depth == 0 {
            return Vec::new();
        }
        let (horizontal, vertical) = self.structure.max_distance_from_center;
        let (bottom, top) = self.structure.dimension_padding;
        let min_y = self.terrain.min_y();
        let max_y = min_y + self.terrain.height() - 1;
        let low = (c.y - vertical).max(min_y.saturating_add(bottom));
        let high = (c.y + vertical).min(max_y.saturating_sub(top));
        let bounds = (low <= high).then(|| BoundingBox::new(c.x - horizontal, low, c.z - horizontal, c.x + horizontal, high, c.z + horizontal));
        let mut placer = Placer {
            p: self,
            max_depth,
            random,
            free: vec![Free { bounds, taken: vec![center.bounding_box] }],
            pieces: vec![center],
            placing: Placing { queues: BTreeMap::new(), highest: None },
        };
        placer.place_children(PieceState { piece: 0, free: 0, depth: 0 });
        while let Some(state) = placer.placing.next() {
            placer.place_children(state);
        }
        placer.pieces
    }
}

struct Placer<'p, 'a> {
    p: &'p Placement<'a>,
    max_depth: i32,
    random: LegacyRandom,
    pieces: Vec<PoolElementStructurePiece>,
    free: Vec<Free>,
    placing: Placing,
}

/// 正在接的那个接口。
struct Source<'a> {
    piece: usize,
    jigsaw: &'a JigsawBlockInfo,
    /// 接口的世界坐标。
    pos: BlockPos,
    /// 接口在这片里有多高。
    local_y: i32,
    /// 接口那一列的地面，用到才查。
    base_height: Option<i32>,
}

impl<'a> Placer<'_, 'a> {
    /// `tryPlacingChildren`。
    fn place_children(&mut self, state: PieceState) {
        let data = self.p.data;
        let (element, position, rotation, bounds) = {
            let piece = &self.pieces[state.piece];
            (piece.element.clone(), piece.position, piece.rotation, piece.bounding_box)
        };
        // 接在这片里面的，空间只算这片自己
        let mut inside: Option<usize> = None;
        let mut jigsaws = Vec::new();
        element.shuffled_jigsaws(data, position, rotation, &mut self.random, &mut jigsaws);
        for jigsaw in &jigsaws {
            let pos = jigsaw.pos.add(position);
            let Some(pool) = self.p.pool(&jigsaw.pool) else { continue };
            let fallback = &data.pools[pool.fallback];
            // minecraft:empty 是空的也往下走，结果一样是什么都不接
            if pool.expanded.is_empty() || (fallback.expanded.is_empty() && !self.is_empty_pool(pool.fallback)) {
                continue;
            }
            let free = if bounds.contains(pos.relative(jigsaw.front)) {
                *inside.get_or_insert_with(|| {
                    self.free.push(Free { bounds: Some(bounds), taken: Vec::new() });
                    self.free.len() - 1
                })
            } else {
                state.free
            };
            let mut candidates: Vec<&'a Arc<StructurePoolElement>> = Vec::with_capacity(pool.expanded.len() + fallback.expanded.len());
            for p in [(state.depth != self.max_depth).then_some(pool), Some(fallback)].into_iter().flatten() {
                let mut order = p.expanded.clone();
                self.random.shuffle(&mut order);
                candidates.extend(order.iter().map(|i| &p.elements[*i as usize].0));
            }
            let mut source = Source { piece: state.piece, jigsaw, pos, local_y: pos.y - bounds.min.y, base_height: None };
            self.connect(&mut source, &candidates, free, state.depth);
        }
    }

    fn is_empty_pool(&self, index: usize) -> bool {
        self.p.data.pool_index.get("minecraft:empty") == Some(&index)
    }

    /// 给一个接口从候选里挑第一个放得下的。
    fn connect(&mut self, source: &mut Source, candidates: &[&'a Arc<StructurePoolElement>], free: usize, depth: i32) {
        let data = self.p.data;
        let expansion = self.p.structure.use_expansion_hack;
        let mut jigsaws: Vec<&JigsawBlockInfo> = Vec::new();
        for element in candidates {
            if element.is_empty() {
                return;
            }
            for rotation in Rotation::get_shuffled(&mut self.random) {
                element.shuffled_jigsaws(data, BlockPos::ZERO, rotation, &mut self.random, &mut jigsaws);
                let shape = element.bounding_box(data, BlockPos::ZERO, rotation);
                // 给将来接在里面的片（村庄房子里的）预留高度
                let expand_to = if expansion && shape.y_span() <= 16 {
                    jigsaws.iter().map(|j| if shape.contains(j.pos.relative(j.front)) { self.child_height(&j.pool) } else { 0 }).max().unwrap_or(0)
                } else {
                    0
                };
                for target in &jigsaws {
                    if can_attach(source.jigsaw, target) && self.place(source, element, rotation, &shape, target, expand_to, free, depth) {
                        return;
                    }
                }
            }
        }
    }

    fn child_height(&self, pool: &str) -> i32 {
        let data = self.p.data;
        self.p.pool(pool).map_or(0, |p| p.max_size(data).max(data.pools[p.fallback].max_size(data)))
    }

    fn base_height(&self, source: &mut Source) -> i32 {
        *source.base_height.get_or_insert_with(|| self.p.terrain.first_free_height(source.pos.x, source.pos.z, Heightmap::WorldSurfaceWg))
    }

    /// 试着把 `element` 按 `target` 接口接上去；放得下就放，返回 `true`。
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        source: &mut Source,
        element: &Arc<StructurePoolElement>,
        rotation: Rotation,
        shape: &BoundingBox,
        target: &JigsawBlockInfo,
        expand_to: i32,
        free: usize,
        depth: i32,
    ) -> bool {
        let source_piece = &self.pieces[source.piece];
        let source_rigid = source_piece.element.projection() == Projection::Rigid;
        let target_rigid = element.projection() == Projection::Rigid;
        let source_box_y = source_piece.bounding_box.min.y;
        let source_ground = source_piece.ground_level_delta;
        let attach = source.pos.relative(source.jigsaw.front);
        let raw = attach.sub(target.pos);
        let delta_y = source.local_y - target.pos.y + source.jigsaw.front.step().1;
        let box_y = if source_rigid && target_rigid { source_box_y + delta_y } else { self.base_height(source) - target.pos.y };
        let up = box_y - (raw.y + shape.min.y);
        let mut bounds = shape.moved(raw.x, raw.y + up, raw.z);
        if expand_to > 0 {
            let size = (expand_to + 1).max(bounds.max.y - bounds.min.y);
            bounds.max.y = bounds.max.y.max(bounds.min.y + size);
        }
        if !self.free[free].fits(&bounds) {
            return false;
        }
        self.free[free].taken.push(bounds);

        let target_ground = if target_rigid { source_ground - delta_y } else { GROUND_LEVEL_DELTA };
        let junction_y = if source_rigid {
            source_box_y + source.local_y
        } else if target_rigid {
            box_y + target.pos.y
        } else {
            self.base_height(source) + delta_y / 2
        };
        let source_projection = self.pieces[source.piece].element.projection();
        self.pieces[source.piece].junctions.push(JigsawJunction {
            source_x: attach.x,
            source_ground_y: junction_y - source.local_y + source_ground,
            source_z: attach.z,
            delta_y,
            dest_projection: element.projection(),
        });
        let position = raw.offset(0, up, 0);
        let mut piece = PoolElementStructurePiece::new(element.clone(), position, target_ground, rotation, bounds, self.p.structure.liquid_settings);
        piece.junctions.push(JigsawJunction {
            source_x: source.pos.x,
            source_ground_y: junction_y - target.pos.y + target_ground,
            source_z: source.pos.z,
            delta_y: -delta_y,
            dest_projection: source_projection,
        });
        self.pieces.push(piece);
        if depth < self.max_depth {
            self.placing.add(PieceState { piece: self.pieces.len() - 1, free, depth: depth + 1 }, source.jigsaw.placement_priority);
        }
        true
    }
}

/// `JigsawBlock.canAttach`。
fn can_attach(source: &JigsawBlockInfo, target: &JigsawBlockInfo) -> bool {
    source.front == target.front.opposite() && (source.rollable || source.top == target.top) && target.name.as_ref().is_none_or(|n| source.target == *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 和 `SequencedPriorityIterator` 一样：同级先进先出，出队途中插进更高的先出，最小值那一级会被丢掉。
    #[test]
    fn placing_order() {
        let mut q = Placing { queues: BTreeMap::new(), highest: None };
        let add = |q: &mut Placing, n: usize, p: i32| q.add(PieceState { piece: n, free: 0, depth: 0 }, p);
        let next = |q: &mut Placing| q.next().map(|s| s.piece);
        add(&mut q, 1, 0);
        add(&mut q, 2, 5);
        add(&mut q, 3, 0);
        add(&mut q, 4, 5);
        assert_eq!(next(&mut q), Some(2));
        add(&mut q, 5, 9);
        add(&mut q, 6, -3);
        assert_eq!([next(&mut q), next(&mut q), next(&mut q), next(&mut q), next(&mut q), next(&mut q)], [Some(5), Some(4), Some(1), Some(3), Some(6), None]);
        add(&mut q, 7, i32::MIN);
        assert_eq!(next(&mut q), Some(7));
        add(&mut q, 8, i32::MIN);
        add(&mut q, 9, 1);
        assert_eq!([next(&mut q), next(&mut q)], [Some(9), None]);
    }
}
