//! 场景测试：远景里的屋顶（openspec 变更 far-roofs，specs/far-roofs/spec.md）。网格和材质要读官方 jar，在 assets 的 `jar_far_roofs`。

use world::{Column, GRASS, id_of, name_of};

/// 屋顶类方块在远景里看得见 / 一列最高的方块
#[test]
fn roofs_are_the_top_of_a_column() {
    let top_with = |name: &str| {
        let id = id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
        let mut c = Column::empty();
        c.set(3, 64, 5, GRASS);
        c.set(3, 69, 5, id);
        assert_eq!(c.get(3, 69, 5), id);
        c.top(3, 5)
    };
    for name in [
        "minecraft:oak_slab[type=bottom,waterlogged=false]",
        "minecraft:stone_brick_slab[type=top,waterlogged=false]",
        "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]",
        "minecraft:glass",
        "minecraft:red_stained_glass",
        "minecraft:tinted_glass",
    ] {
        assert_eq!(top_with(name), (69, id_of(name).unwrap()), "{name} 要算");
    }
    for name in [
        "minecraft:oak_slab[type=bottom,waterlogged=true]",
        "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=true]",
        "minecraft:glass_pane",
        "minecraft:snow[layers=1]",
        "minecraft:white_carpet",
    ] {
        let (y, id) = top_with(name);
        assert_eq!((y, id), (64, GRASS), "{name} 不该算，得到 {}", name_of(id));
    }
}
