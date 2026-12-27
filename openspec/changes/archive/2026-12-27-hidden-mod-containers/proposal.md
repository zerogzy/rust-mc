# 模组容器里的东西不发给客户端

## Why

模组的方块实体现在整份发给客户端，改过的客户端不用打开就看得到抽屉里有什么。原版 `BlockEntity.getUpdateTag` 默认是空的，要显示的才自己写。`demo\联机剩下的.md` 第 20 条。

## What Changes

- 模组的方块实体默认只发有几格，里面的东西和模组自己的数据不发。
- 画面要用的，登记时加 `BlockEntityType::synced()`，照旧整份发。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `block-entity-sync`：需求「看不见的不发」加上模组的容器。

## Impact

- `crates/sim/src/block_entity.rs`、`crates/server/src/sync/block_entity.rs`；测试模组的 `bin` 有渲染器，加上 `synced()`。
- `mods/mcwfurnitures` 的柜台不改代码，里面的东西不再发。
- 兼容桥装的 jar 模组也不发，桥上还没有方块实体渲染器。
- 协议、存档不变。
