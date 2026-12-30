//! 物品模型在架子上、头上的摆法（`ItemTransforms` 的 `on_shelf`、`head`）。要读本机的官方 26.3 jar，找不到就失败。

use world::blocks::reg;

#[test]
fn jar_shelf_and_head_transforms_are_baked() {
    let path = assets::find_jar(None).expect("找不到本机的官方 26.3 客户端 jar，这个测试要用它");
    let jar = assets::Jar::open(&path).expect("打开官方 jar");
    let v = assets::bake::bake(&jar, &[]).expect("烘焙").visuals;
    // 和物品表一一对应
    let look = |name: &str| &v.items[reg().items.iter().position(|i| i.name == name).unwrap_or_else(|| panic!("没有物品 {name}"))];
    // block/block.json：架子上转半圈；头上没写，不动
    let stone = look("stone");
    assert_eq!((stone.shelf.rot, stone.shelf.trans, stone.shelf.scale), ([0.0, 180.0, 0.0], [0.0; 3], [1.0; 3]));
    assert_eq!((stone.head.rot, stone.head.trans, stone.head.scale), ([0.0; 3], [0.0; 3], [1.0; 3]));
    // item/generated.json：头上有，架子上没有
    let apple = look("apple");
    assert_eq!((apple.head.rot, apple.head.trans, apple.head.scale), ([0.0, 180.0, 0.0], [0.0, 13.0, 7.0], [1.0; 3]));
    assert_eq!((apple.shelf.rot, apple.shelf.trans, apple.shelf.scale), ([0.0; 3], [0.0; 3], [1.0; 3]));
}
