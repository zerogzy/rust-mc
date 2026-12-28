//! 场景测试：真实地球是模组（openspec 变更 earth-mod，specs/earth-mod/spec.md「真实地球是模组」）。
//!
//! 只装 `real_earth`，不装进全局；地形用 `real_earth::stub` 的平地，不下载数据。
//! 「老世界」「新建世界的选项」「不装也能玩」在 crates/client/src/scenario_earth_mod.rs。

use real_earth::stub::{self, Stub};
use sim::hooks::{Env, build_all};
use std::sync::Arc;
use world::{BlockId, Column, GRASS, STONE};

/// earth-mod / 真实地球是模组 / 登记的预设
#[test]
fn registered_presets() {
    let built = build_all(&[&trees::MOD, &real_earth::MOD], &Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
    let r = &built.generators;
    let ids: Vec<&str> = r.presets().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["minecraft:normal", "minecraft:flat", "real_earth:earth"], "世界预设的次序");

    let p = r.preset("rmc:earth").expect("按老名字 rmc:earth 应查得到预设");
    assert_eq!(p.id.as_str(), "real_earth:earth", "老名字查到的预设");
    // 需求正文：生成器也叫这个名字，老名字也是它的别名
    assert_eq!(p.overworld.generator.as_str(), "real_earth:earth", "预设用的生成器");
    let old = world::Identifier::parse("rmc:earth").expect("合法的名字");
    assert!(r.has_generator(old), "按老名字 rmc:earth 应查得到生成器");
    assert_eq!(r.resolve_generator(old).as_str(), "real_earth:earth", "老名字查到的生成器");
}

/// 记哈希那时候的编号：机械的炉子（`stove`）前面当时还有农夫琐事2 的 290 个方块状态、枪械的 8 个和家具的 5639 个，搬成模组以后后面的都往前移了这么多；
/// 烧烤架前面还有屠宰工艺的 1092 个、森罗酒馆的 4004 个和玉米乐事的 59 个，厨房的炉灶前面还有农夫乐事的 2548 个，锇矿前面还有精妙背包的 40 个，也搬走了。
fn recorded(b: BlockId) -> BlockId {
    let first = |name| world::blocks::reg().default_of(name).expect("测试里老模组都装着");
    b + if b >= first("grill") { 1092 + 4004 + 59 } else { 0 } + if b >= first("cookery_stove") { 298 + 5639 + 2548 } else { 0 } + if b >= first("osmium_ore") { 40 } else { 0 }
}

/// 从 y = 0 到 2047 逐格的 FNV-1a（和搬家之前 crates/world/tests/terrain_unchanged.rs 里的一样）。
fn hash(cols: &[Arc<Column>]) -> u64 {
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
