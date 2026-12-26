# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| vanilla-saplings / 树苗照原版长成树 | 单棵橡树苗 | `sim/tests/scenario/vanilla_saplings.rs` `single_oak` |
| | 2×2 云杉 | 同上 `big_spruce` |
| | 单棵深色橡树苗 | 同上 `single_dark_oak` |
| | 头顶被挡住 | 同上 `blocked_above` |
| | 超平坦也能长 | 同上 `every_kind_grows_without_a_generator` |
| vanilla-saplings / 没有原版 jar 时树苗不长 | 没有 jar | 同上 `no_jar` |
| foliage-look / 花草树叶默认照原版画 | 两块挨着的树叶 | `world/tests/scenario_foliage_look.rs` `touching_leaves_keep_inner_faces` |
| | 树叶挡着的石头 | 同上 `stone_behind_leaves_is_drawn` |
| | 远景的树叶 | 同上 `far_leaves_are_solid` |
| foliage-look / 落叶照原版 | 落到地上 | `client/src/leaf_fall.rs` `gone_on_the_ground` |
| | 一直没落地 | 同上 `gone_after_its_lifetime` |
| foliage-look / 模组打开活动画法 | 打开蓬松壳 | `world/tests/scenario_shaderpack_mesh.rs` `打开蓬松壳的树叶` |
| trees / 树苗分段长成圆枝干的树 | 每种树都能长成、砍断整棵倒 | `mods/trees/tests/scenario/trees.rs` `trees_grow_and_topple` |
| | 不装时不长枝干 | `sim/tests/scenario/vanilla_saplings.rs`（长出来的是整块的原木） |
| trees / 默认不装，真实地球带着它 | 默认的模组列表 | `modlist/tests/scenario/mod_loading.rs` |
| | 只写真实地球 | 同上 `真实地球要带着树木` |
| trees / 活动画法 | 三种都开 | `mods/trees/tests/scenario/trees.rs` `all_foliage_looks_are_on` |

另加：`mods/trees/tests/scenario/trees.rs` `second_tree_rules_is_refused`，两个模组都登记树的规则时启动报错。

## 搬走的断言

`trees_grow_and_topple` 从 `sim/tests/integration/machines.rs` 原样搬进模组，断言没改，只在建世界时装上 `trees`。

## 截图

调试版客户端、原版地形、同一个位置的 `--ui-test trees`，看过，正常：不装模组时树干是整块原木、树叶是方块；`--mods trees` 时有弯曲的枝干、蓬松的树叶和落叶。
