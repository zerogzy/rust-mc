//! 场景测试：几个世界的实体不重号（openspec 变更 level-identity，`specs/levels/spec.md`），掉落物的部分。
//! 生物、投射物、展示框的在 `crates/sim/tests/scenario/levels.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::Drops;
use glam::DVec3;
use sim::item::Stack;

/// 扔出一个石头，返回它的编号。
fn stone(d: &mut Drops) -> u32 {
    let before = d.list.len();
    let s = Stack::named("stone", 1).expect("前提：物品表里有石头");
    d.spawn_item(DVec3::new(0.5, 64.0, 0.5), DVec3::ZERO, s, 10);
    assert_eq!(d.list.len(), before + 1, "前提：扔一次多一个掉落物");
    d.list[before].id
}

/// levels / 几个世界的实体不重号 / 掉落物和物件（掉落物）
#[test]
fn drops_do_not_collide() {
    let (mut a, mut b) = (Drops::new(), Drops::new());
    b.share_ids(&a);
    let (first, second) = (stone(&mut a), stone(&mut b));
    assert_ne!(first, second, "甲、乙扔出的石头的编号应不同");
}

/// levels / 几个世界的实体不重号 / 需求正文：没有共用的世界各从 1 数起
#[test]
fn drops_that_do_not_share_count_from_one() {
    let (mut a, mut b) = (Drops::new(), Drops::new());
    assert_eq!([stone(&mut a), stone(&mut b), stone(&mut a)], [1, 1, 2], "没有共用时，甲、乙、甲的掉落物的编号");
}
