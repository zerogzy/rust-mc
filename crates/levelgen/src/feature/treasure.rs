// 照抄原版 26.3 net/minecraft/world/level/levelgen/structure/structures/BuriedTreasurePieces.java 的 postProcess、
// net/minecraft/world/level/levelgen/structure/StructurePiece.java 的 reorient 和 createChest
// 改动：箱子的方块实体不在这里建，位置和战利品种子还给调用方。

use structure::{BlockPos, Direction, Heightmap, Rotation};

use super::blocks::{B, State};
use super::data::FeatureData;
use super::random::WorldgenRandom;
use super::world::{PosExt, WorldGenLevel, World};

/// 在 (x, z) 这一列埋一个宝藏：从海底往下找到第一格下面是石头或砂岩的，周围空着的面堵上，放箱子。
/// 给箱子的位置和战利品种子；一直没找到的、那里本来就是箱子的给 `None`，不取随机数。
pub fn place_treasure(data: &FeatureData, level: &mut dyn WorldGenLevel, random: &mut WorldgenRandom, x: i32, z: i32) -> Option<(BlockPos, i64)> {
    let world = &mut World { level, data };
    let mut pos = BlockPos::new(x, world.surface(Heightmap::OceanFloorWg, x, z), z);
    let soft = |s: State| s.is_air() || s.block() == B.water || s.block() == B.lava;
    while pos.y > world.level.min_y() {
        let (current, below) = (world.get(pos), world.get(pos.below()));
        if ![B.sandstone, B.stone, B.andesite, B.granite, B.diorite].contains(&below.block()) {
            pos = pos.below();
            continue;
        }
        let cover = if soft(current) { B.sand.default_state() } else { current };
        for d in [Direction::Down, Direction::Up, Direction::North, Direction::South, Direction::West, Direction::East] {
            let side = pos.relative(d);
            if soft(world.get(side)) {
                let hanging = d != Direction::Up && soft(world.get(side.below()));
                world.set(side, if hanging { below } else { cover });
            }
        }
        if pos.y >= world.level.min_y() + world.level.height() || current.block() == B.chest {
            return None;
        }
        let chest = reorient(world, pos);
        if !world.set(pos, chest) || world.get(pos).block() != B.chest {
            return None;
        }
        return Some((pos, random.next_long()));
    }
    None
}

/// 箱子朝哪边：旁边有箱子的不动；只有一边是实心的背对它；不然从北边起找一个不挡着的。
fn reorient(world: &World, pos: BlockPos) -> State {
    let chest = B.chest.default_state();
    let solid = |d: Direction| world.get(pos.relative(d)).is_solid_render();
    let mut only = None;
    for d in Direction::HORIZONTAL {
        if world.get(pos.relative(d)).block() == B.chest {
            return chest;
        }
        if solid(d) {
            if only.is_some() {
                only = None;
                break;
            }
            only = Some(d);
        }
    }
    let facing = only.map(Direction::opposite).unwrap_or_else(|| {
        let mut d = Direction::North;
        if solid(d) {
            d = d.opposite();
        }
        if solid(d) {
            d = d.rotate(Rotation::Clockwise90);
        }
        if solid(d) {
            d = d.opposite();
        }
        d
    });
    chest.with("facing", facing.name())
}
