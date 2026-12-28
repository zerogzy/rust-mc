//! 真实地球那套代码生成的方块和 vanilla-terrain 改动之前一样（openspec 变更 vanilla-terrain，任务 1.2）。
//! 哈希是在改动之前的 main（`7d30766`）上记的；改了地形才能改它。

use real_earth::stub::{self, Stub};
use world::terrain_gen::Terrain;
use world::{BlockId, Column, GRASS, STONE};

/// 记哈希那时候的编号：机械的矿前面当时还有搬成模组的老内容，搬走以后都往前移了这么多：
/// 农夫琐事2、枪械的 298 个方块状态，家具 5639，农夫乐事 2548，屠宰工艺 1092，森罗酒馆 4004，玉米乐事 59，精妙背包 40，森罗厨房和烧烤 7511。
fn recorded(b: BlockId) -> BlockId {
    let ore = world::blocks::reg().default_of("osmium_ore").expect("测试里老模组都装着");
    if b >= ore { b + 298 + 5639 + 2548 + 1092 + 4004 + 59 + 40 + 7511 } else { b }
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
