//! block-behavior 能力在 world 层的场景测试（openspec 变更 mod-registry，任务 7.2，
//! 规格 `openspec/specs/block-behavior/spec.md`）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装带 `rmc_test_a:watcher` 的，别的测试用自动装的那份。
//!
//! 只有「外形、遮挡和挡光在注册时定下 / 不遮挡的方块不剔除邻居的面」一个场景：world 不能用 modtest、sim，
//! 所以测试方块 `rmc_test_a:watcher` 在本文件里用 `Builder` 注册（和测试模组 `rmc_test_a` 的一样：
//! 属性 `covered`，`no_occlusion`，形状整格），装进全局注册表（这个测试二进制只有本文件的测试，第一件事就装）。
//!
//! 怎么判断"石头朝 +x 的面画出来了"：`mesh_section` 把面按朝向分桶，`faces` 里前 `counts[0]` 个是第 0 桶（+X 朝向）。
//! 整格方块的面 word0（u64 的低 32 位）里 bit 0..20 是位置和大小、bit 20..23 是朝向、bit 23 为 0；word1 是材质。
//! 先单独网格化"只有 (0,64,0) 一块石头"的区段，取出它第 0 桶的面（就是这块石头朝 +x 的那一面）当作要找的面；
//! 再在 (1,64,0) 放 watcher 网格化，断言第 0 桶里还有这一面。另外对照：(1,64,0) 换成石头（会遮挡）时第 0 桶里
//! 没有这一面，证明判断方法分得出画了和没画。

use std::sync::OnceLock;
use world::blocks::{BlockProps, Builder, Property, Shapes, StateView, install, reg};
use world::mesh::{P, mesh_section, pidx};
use world::{AIR, BlockId, Identifier, STONE};

const FULL: [f32; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// 注册 `rmc_test_a:watcher` 并装进全局注册表（只装一次），返回它的默认状态。
fn watcher() -> BlockId {
    static W: OnceLock<BlockId> = OnceLock::new();
    *W.get_or_init(|| {
        let mut b = Builder::vanilla();
        let props = BlockProps::of().prop(Property::bool("covered")).no_occlusion();
        let mut full = |_: &StateView| Shapes { outline: vec![FULL], collision: vec![FULL], occlusion: vec![FULL] };
        let id = Identifier::parse("rmc_test_a:watcher").unwrap();
        b.block(id, &props, &mut full).expect("注册 rmc_test_a:watcher");
        let r = b.finish().expect("建注册表");
        install(r).unwrap_or_else(|e| panic!("装注册表失败：{e}"));
        reg().default_of("rmc_test_a:watcher").expect("装好后应能查到 rmc_test_a:watcher")
    })
}

/// 区段 (0,4,0)（y 64..80）：(0,64,0) 是石头，(1,64,0) 是 `east`（None = 空气），其余空气。
/// 返回网格化后第 0 桶（+X 朝向）里的面。
fn plus_x_faces(east: Option<BlockId>) -> Vec<u64> {
    let mut padded = vec![AIR; P * P * P];
    // 带 1 格边框：区段内坐标 + 1
    padded[pidx(1, 1, 1)] = STONE;
    if let Some(e) = east {
        padded[pidx(2, 1, 1)] = e;
    }
    let m = mesh_section(&padded, [0, 4, 0], false, true).expect("区段里有方块，应有网格");
    m.faces[..m.counts[0] as usize].to_vec()
}

// block-behavior / 外形、遮挡和挡光在注册时定下 / 不遮挡的方块不剔除邻居的面
#[test]
fn 不遮挡的方块不剔除邻居的面() {
    let w = watcher();
    assert_eq!(reg().block(w).name, "rmc_test_a:watcher", "前提：装上的是 rmc_test_a:watcher");

    // 只有一块石头时，第 0 桶里只有它朝 +x 的那一面
    let alone = plus_x_faces(None);
    assert_eq!(alone.len(), 1, "只有一块石头时，+X 桶里应只有它朝 +x 的那一面：{alone:x?}");
    let stone_face = alone[0];
    assert_eq!(stone_face as u32 & (1 << 23), 0, "石头的面应是整格方块的面（bit 23 为 0）");
    assert_eq!((stone_face as u32 >> 20) & 7, 0, "+X 桶里的面朝向应是 0（+X）");

    // 对照：旁边是石头（遮挡）时这一面被剔除
    let culled = plus_x_faces(Some(STONE));
    assert!(!culled.contains(&stone_face), "对照：(1,64,0) 是石头时，(0,64,0) 朝 +x 的面应被剔除：{culled:x?}");

    // 旁边是不遮挡的 watcher 时这一面画出来了
    let drawn = plus_x_faces(Some(w));
    assert!(drawn.contains(&stone_face), "(1,64,0) 是不遮挡的 watcher 时，(0,64,0) 石头朝 +x 的面应画出来：要找 {stone_face:x}，+X 桶里是 {drawn:x?}");
}
