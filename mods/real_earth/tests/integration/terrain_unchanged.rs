//! 真实地球那套代码生成的方块和 vanilla-terrain 改动之前一样（openspec 变更 vanilla-terrain，任务 1.2）。
//! 哈希是在改动之前的 main（`7d30766`）上记的；改了地形才能改它。

use real_earth::stub::{self, Stub};
use world::terrain_gen::Terrain;
use world::{BlockId, Column, GRASS, STONE};

/// 记哈希那时候的编号：机械的炉子（`stove`）前面当时还有农夫琐事2 的 290 个方块状态、枪械的 8 个和家具的 5639 个，搬成模组以后后面的都往前移了这么多；
/// 烧烤架前面还有屠宰工艺的 1092 个、森罗酒馆的 4004 个和玉米乐事的 59 个，厨房的炉灶前面还有农夫乐事的 2548 个，锇矿前面还有精妙背包的 40 个，也搬走了。
fn recorded(b: BlockId) -> BlockId {
    let first = |name| world::blocks::reg().default_of(name).expect("测试里老模组都装着");
    b + if b >= first("grill") { 1092 + 4004 + 59 } else { 0 } + if b >= first("cookery_stove") { 298 + 5639 + 2548 } else { 0 } + if b >= first("osmium_ore") { 40 } else { 0 }
}

/// 从 y = 0 到 2047 逐格的 FNV-1a。
fn hash(cols: &[std::sync::Arc<Column>]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for c in cols {
        for y in 0..2048 {
            for z in 0..16 {
                for x in 0..16 {
                    for b in recorded(c.get(x, y, z)).to_le_bytes() {
                        h = (h ^ b as u64).wrapping_mul(0x100_0000_01B3);
                    }
                }
            }
        }
    }
    h
}

fn flat(top: i32, id: BlockId, code: &'static str) -> Terrain {
    stub::terrain(Stub::flat(top, id, code), None, &Default::default())
}

/// vanilla-terrain / world-generator / 厚平地和真实地球不变 / 真实地球的代码
#[test]
fn earth_code_on_flat_ground() {
    let opened = [(200, STONE, "Cfb", u128::MAX), (90, GRASS, "ET", 0)].map(|(top, id, code, open)| {
        let t = flat(top, id, code);
        hash(&[(0, 0), (-3, 7)].map(|(x, z)| t.column(x, z, open).expect("平地不用下载")))
    });
    assert_eq!(opened, [0x76363eee869d21ea, 0xda892e9709c1700f], "{opened:#x?}");
}
