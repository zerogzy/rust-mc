// 照抄原版 26.3 net/minecraft/world/level/levelgen/structure/templatesystem/StructureTemplate.java 的 updateShapeAtEdge、
// net/minecraft/world/phys/shapes/DiscreteVoxelShape.java 的 forAllFaces

use structure::{BlockPos, BoundingBox, Direction};

use super::block_rules::update_shape;
use super::world::World;

/// 包围盒里放过方块的格子（`BitSetDiscreteVoxelShape`）。
pub(crate) struct Shape {
    min: BlockPos,
    size: [i32; 3],
    full: Vec<bool>,
}

impl Shape {
    pub fn new(bounds: BoundingBox) -> Self {
        let d = bounds.max.sub(bounds.min);
        let size = [d.x + 1, d.y + 1, d.z + 1];
        Self { min: bounds.min, size, full: vec![false; size.iter().product::<i32>() as usize] }
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        ((x * self.size[1] + y) * self.size[2] + z) as usize
    }

    /// 要在包围盒里。
    pub fn fill(&mut self, pos: BlockPos) {
        let d = pos.sub(self.min);
        let i = self.index([d.x, d.y, d.z]);
        self.full[i] = true;
    }

    pub fn is_full(&self, pos: BlockPos) -> bool {
        let d = pos.sub(self.min);
        self.full[self.index([d.x, d.y, d.z])]
    }

    /// 露在外面的每个面：（方块位置，朝外的方向）。先是 z 向的面，再是 y 向、x 向。
    fn faces(&self) -> Vec<(BlockPos, Direction)> {
        let mut out = Vec::new();
        // 沿第三个轴一条线一条线地走，前两个是外层循环的轴
        for (a, b, c, low, high) in [
            (0, 1, 2, Direction::North, Direction::South),
            (2, 0, 1, Direction::Down, Direction::Up),
            (1, 2, 0, Direction::West, Direction::East),
        ] {
            for i in 0..self.size[a] {
                for j in 0..self.size[b] {
                    let mut last = false;
                    for k in 0..=self.size[c] {
                        let cell = |k: i32| {
                            let mut v = [0; 3];
                            (v[a], v[b], v[c]) = (i, j, k);
                            v
                        };
                        let full = k != self.size[c] && self.full[self.index(cell(k))];
                        if full != last {
                            let ([x, y, z], d) = if full { (cell(k), low) } else { (cell(k - 1), high) };
                            out.push((self.min.offset(x, y, z), d));
                        }
                        last = full;
                    }
                }
            }
        }
        out
    }
}

/// 沿着放过的方块的外皮，让里外两边互相按邻居更新一次。
pub(crate) fn update_shape_at_edge(world: &mut World, shape: &Shape) {
    for (pos, d) in shape.faces() {
        let outside = pos.relative(d);
        let (state, neighbor) = (world.get(pos), world.get(outside));
        let new_state = update_shape(world, state, pos, d, neighbor);
        if new_state != state {
            world.set(pos, new_state);
        }
        let new_neighbor = update_shape(world, neighbor, outside, d.opposite(), new_state);
        if new_neighbor != neighbor {
            world.set(outside, new_neighbor);
        }
    }
}
