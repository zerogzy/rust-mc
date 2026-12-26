# Factory Mechanics 1.0.1 的缺口清单

`crates/sim/tests/jar_factory_mechanics.rs` 的输出（2026-12-26）：196 个函数文件全部解析得过，188 个不缺东西，8 个用到了引擎还没有的（上一个变更时是 23 个）。
重新生成：`cargo test -p sim --test jar_factory_mechanics -- --nocapture`。只列缺东西的函数。

## 缺什么（几个函数用到）

- 命令 advancement：3
- 方块 minecraft:grindstone：3
- 实体 minecraft:item_frame：1
- 方块 minecraft:nether_wart：1

## 每个函数

- `sfm:block/check`：实体 minecraft:item_frame
- `sfm:block/grindstone/power`：方块 minecraft:grindstone
- `sfm:harvester/action/start`：方块 minecraft:nether_wart
- `sfm:item_frame_placed`：命令 advancement
- `sfm:load`：命令 advancement
- `sfm:millstone/place`：方块 minecraft:grindstone
- `sfm:millstone/tick`：方块 minecraft:grindstone
- `sfm:tick/3s`：命令 advancement
