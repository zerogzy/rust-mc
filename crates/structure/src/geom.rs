//! 位置、方向、旋转、包围盒（`BlockPos`、`Direction`、`Rotation`、`FrontAndTop`、`BoundingBox`）。

use crate::random::LegacyRandom;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, PartialOrd, Ord)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const ZERO: BlockPos = BlockPos::new(0, 0, 0);

    pub const fn new(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos { x, y, z }
    }
    // 坐标来自文件，加减照 Java 溢出回绕，不 panic。
    pub fn offset(self, x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(self.x.wrapping_add(x), self.y.wrapping_add(y), self.z.wrapping_add(z))
    }
    pub fn add(self, o: BlockPos) -> BlockPos {
        self.offset(o.x, o.y, o.z)
    }
    pub fn sub(self, o: BlockPos) -> BlockPos {
        BlockPos::new(self.x.wrapping_sub(o.x), self.y.wrapping_sub(o.y), self.z.wrapping_sub(o.z))
    }
    pub fn relative(self, d: Direction) -> BlockPos {
        let (x, y, z) = d.step();
        self.offset(x, y, z)
    }
    /// 绕原点旋转（`StructureTemplate.transform`，没有镜像，轴心在原点）。
    pub fn rotate(self, r: Rotation) -> BlockPos {
        let BlockPos { x, y, z } = self;
        match r {
            Rotation::None => self,
            Rotation::Clockwise90 => BlockPos::new(z.wrapping_neg(), y, x),
            Rotation::Clockwise180 => BlockPos::new(x.wrapping_neg(), y, z.wrapping_neg()),
            Rotation::Counterclockwise90 => BlockPos::new(z, y, x.wrapping_neg()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, PartialOrd, Ord)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> ChunkPos {
        ChunkPos { x, z }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Direction {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl Direction {
    /// `Direction.Plane.HORIZONTAL` 的次序，随机挑方向按它。
    pub const HORIZONTAL: [Direction; 4] = [Direction::North, Direction::East, Direction::South, Direction::West];

    pub fn step(self) -> (i32, i32, i32) {
        match self {
            Direction::Down => (0, -1, 0),
            Direction::Up => (0, 1, 0),
            Direction::North => (0, 0, -1),
            Direction::South => (0, 0, 1),
            Direction::West => (-1, 0, 0),
            Direction::East => (1, 0, 0),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Direction::Down => "down",
            Direction::Up => "up",
            Direction::North => "north",
            Direction::South => "south",
            Direction::West => "west",
            Direction::East => "east",
        }
    }
    pub fn by_name(name: &str) -> Option<Direction> {
        use Direction::*;
        [Down, Up, North, South, West, East].into_iter().find(|d| d.name() == name)
    }
    pub fn opposite(self) -> Direction {
        match self {
            Direction::Down => Direction::Up,
            Direction::Up => Direction::Down,
            Direction::North => Direction::South,
            Direction::South => Direction::North,
            Direction::West => Direction::East,
            Direction::East => Direction::West,
        }
    }
    pub fn rotate(self, r: Rotation) -> Direction {
        match Direction::HORIZONTAL.iter().position(|d| *d == self) {
            Some(i) => Direction::HORIZONTAL[(i + r as usize) % 4],
            None => self,
        }
    }
}

/// 次序和原版 `Rotation` 一致，随机挑旋转按它。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Rotation {
    #[default]
    None,
    Clockwise90,
    Clockwise180,
    Counterclockwise90,
}

impl Rotation {
    pub const ALL: [Rotation; 4] = [Rotation::None, Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90];

    /// 原版 `getSerializedName`。
    pub fn name(self) -> &'static str {
        match self {
            Rotation::None => "none",
            Rotation::Clockwise90 => "clockwise_90",
            Rotation::Clockwise180 => "180",
            Rotation::Counterclockwise90 => "counterclockwise_90",
        }
    }
    pub(crate) fn get_random(random: &mut LegacyRandom) -> Rotation {
        Rotation::ALL[random.next_int_bound(4) as usize]
    }
    pub(crate) fn get_shuffled(random: &mut LegacyRandom) -> [Rotation; 4] {
        let mut all = Rotation::ALL;
        random.shuffle(&mut all);
        all
    }
}

/// 镜像（`Mirror`）。放模板时先镜像、再旋转。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Mirror {
    #[default]
    None,
    /// 沿 z 翻：南北对调。
    LeftRight,
    /// 沿 x 翻：东西对调。
    FrontBack,
}

impl Mirror {
    /// `StructureTemplate.transform` 里镜像的那一半，绕原点。
    pub fn pos(self, p: BlockPos) -> BlockPos {
        match self {
            Mirror::None => p,
            Mirror::LeftRight => BlockPos { z: p.z.wrapping_neg(), ..p },
            Mirror::FrontBack => BlockPos { x: p.x.wrapping_neg(), ..p },
        }
    }

    pub fn direction(self, d: Direction) -> Direction {
        match (self, d) {
            (Mirror::LeftRight, Direction::North | Direction::South) | (Mirror::FrontBack, Direction::East | Direction::West) => d.opposite(),
            _ => d,
        }
    }
}

/// 包围盒，两头都含。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct BoundingBox {
    pub min: BlockPos,
    pub max: BlockPos,
}

impl BoundingBox {
    pub const fn new(min_x: i32, min_y: i32, min_z: i32, max_x: i32, max_y: i32, max_z: i32) -> BoundingBox {
        BoundingBox { min: BlockPos::new(min_x, min_y, min_z), max: BlockPos::new(max_x, max_y, max_z) }
    }
    pub fn from_corners(a: BlockPos, b: BlockPos) -> BoundingBox {
        BoundingBox::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z), a.x.max(b.x), a.y.max(b.y), a.z.max(b.z))
    }
    pub fn contains(&self, p: BlockPos) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y && p.z >= self.min.z && p.z <= self.max.z
    }
    pub fn intersects(&self, o: &BoundingBox) -> bool {
        self.max.x >= o.min.x && self.min.x <= o.max.x && self.max.z >= o.min.z && self.min.z <= o.max.z && self.max.y >= o.min.y && self.min.y <= o.max.y
    }
    pub fn moved(&self, x: i32, y: i32, z: i32) -> BoundingBox {
        BoundingBox { min: self.min.offset(x, y, z), max: self.max.offset(x, y, z) }
    }
    pub fn union(&self, o: &BoundingBox) -> BoundingBox {
        let (a, b, c, d) = (self.min, o.min, self.max, o.max);
        BoundingBox::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z), c.x.max(d.x), c.y.max(d.y), c.z.max(d.z))
    }
    pub fn inflated_by(&self, n: i32) -> BoundingBox {
        BoundingBox { min: self.min.offset(-n, -n, -n), max: self.max.offset(n, n, n) }
    }
    pub fn y_span(&self) -> i32 {
        self.max.y - self.min.y + 1
    }
    pub fn center(&self) -> BlockPos {
        let mid = |a: i32, b: i32| a + (b - a + 1) / 2;
        BlockPos::new(mid(self.min.x, self.max.x), mid(self.min.y, self.max.y), mid(self.min.z, self.max.z))
    }
}
