# Factory Mechanics 1.0.1 的缺口清单

`crates/sim/tests/jar_factory_mechanics.rs` 的输出（2026-12-26）：196 个函数文件全部解析得过，173 个不缺东西，23 个用到了引擎还没有的（上一个变更时是 108 个）。
重新生成：`cargo test -p sim --test jar_factory_mechanics -- --nocapture`。只列缺东西的函数。

## 缺什么（几个函数用到）

- 命令 loot：9
- 命令 item：5
- 命令 advancement：3
- 方块 minecraft:grindstone：3
- 实体 minecraft:item_frame：1
- 容器方块里的物品：1
- 方块 minecraft:nether_wart：1
- 粒子 minecraft:item 的参数：1
- 谓词：1

## 每个函数

- `sfm:block/check`：实体 minecraft:item_frame
- `sfm:block/grindstone/power`：方块 minecraft:grindstone
- `sfm:chute/destroy`：命令 loot
- `sfm:chute/tick_1s`：容器方块里的物品
- `sfm:drill/destroy`：命令 loot
- `sfm:drill/tick`：命令 item
- `sfm:fan/destroy`：命令 loot
- `sfm:fan/tick`：命令 item
- `sfm:fan/tick_5t`：谓词
- `sfm:harvester/action/break/trace`：命令 loot
- `sfm:harvester/action/start`：命令 loot、方块 minecraft:nether_wart
- `sfm:harvester/destroy`：命令 loot
- `sfm:harvester/tick`：命令 item
- `sfm:item_frame_placed`：命令 advancement
- `sfm:load`：命令 advancement
- `sfm:millstone/destroy`：命令 loot
- `sfm:millstone/particle`：粒子 minecraft:item 的参数
- `sfm:millstone/place`：方块 minecraft:grindstone
- `sfm:millstone/tick`：方块 minecraft:grindstone、命令 item
- `sfm:saw/action/break/silk_touch`：命令 loot
- `sfm:saw/destroy`：命令 loot
- `sfm:saw/tick`：命令 item
- `sfm:tick/3s`：命令 advancement
