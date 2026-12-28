//! 方块的碰撞形状，分三种：没有、整格、几个小盒子（台阶、楼梯、栅栏……）。
//! 形状取自 `world::blocks` 的注册表（和实体碰撞用的是同一份）。
//!
//! 和实体碰撞不同：物理结构撞树叶也算撞（模组 `passablefoliage` 只让实体穿过树叶，不适用于几千方块的船）。

use std::sync::LazyLock;
use world::blocks::{Box6, reg};
use world::{AIR, BlockId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    None,
    Full,
    Boxes(&'static [Box6]),
}

impl Shape {
    #[inline]
    pub fn collides(&self) -> bool {
        !matches!(self, Shape::None)
    }
}

static TABLE: LazyLock<Vec<Shape>> = LazyLock::new(|| (0..reg().states.len() as BlockId).map(compute).collect());

#[inline]
pub fn of(id: BlockId) -> Shape {
    TABLE[id as usize]
}

fn compute(id: BlockId) -> Shape {
    if id == AIR {
        return Shape::None;
    }
    let boxes = reg().collision(id);
    match boxes {
        [] => Shape::None,
        [b] if b[0] <= 0.0 && b[1] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0 => Shape::Full,
        _ => Shape::Boxes(boxes),
    }
}

/// 六个方向：+x −x +y −y +z −z（下标 0..6）。
pub const DIRS: [glam::IVec3; 6] = [
    glam::IVec3::X,
    glam::IVec3::NEG_X,
    glam::IVec3::Y,
    glam::IVec3::NEG_Y,
    glam::IVec3::Z,
    glam::IVec3::NEG_Z,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(of(AIR), Shape::None);
        assert_eq!(of(world::id_of("stone").unwrap()), Shape::Full);
        assert_eq!(of(world::id_of("poppy").unwrap()), Shape::None);
        assert!(matches!(of(world::id_of("oak_slab").unwrap()), Shape::Boxes(_)));
        assert!(matches!(of(world::id_of("oak_leaves").unwrap()), Shape::Full));
    }
}
