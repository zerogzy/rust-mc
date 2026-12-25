//! 场景测试：真实地球是模组（openspec 变更 earth-mod，specs/earth-mod/spec.md「真实地球是模组」）。
//!
//! 只装 `real_earth`，不装进全局；地形用 `real_earth::stub` 的平地，不下载数据。
//! 「老世界」「新建世界的选项」「不装也能玩」在 crates/client/src/scenario_earth_mod.rs。

use real_earth::stub::{self, Stub};
use std::sync::Arc;
use world::{Column, GRASS, STONE};


/// 从 y = 0 到 2047 逐格的 FNV-1a（和搬家之前 crates/world/tests/terrain_unchanged.rs 里的一样）。
fn hash(cols: &[Arc<Column>]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for c in cols {
        for y in 0..2048 {
            for z in 0..16 {
                for x in 0..16 {
                    for b in c.get(x, y, z).to_le_bytes() {
                        h = (h ^ b as u64).wrapping_mul(0x100_0000_01B3);
                    }
                }
            }
        }
    }
    h
}

/// earth-mod / 真实地球是模组 / 逐方块不变
///
/// 哈希是在 vanilla-terrain 改动之前的 main（`7d30766`）上记的；改了地形才能改它。
#[test]
fn blocks_unchanged() {
    let got = [(200, STONE, "Cfb", u128::MAX), (90, GRASS, "ET", 0)].map(|(top, id, code, open)| {
        let t = stub::terrain(Stub::flat(top, id, code), None, &Default::default());
        hash(&[(0, 0), (-3, 7)].map(|(x, z)| t.column(x, z, open).expect("平地不用下载")))
    });
    assert_eq!(got, [0x76363eee869d21ea, 0xda892e9709c1700f], "{got:#x?}");
}
