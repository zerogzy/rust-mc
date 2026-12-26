# 提案：world-objects-sync

## Why

联机时画面还缺一批东西：展示框、盔甲架、落沙、点燃的 TNT、扔出去的瓶子、闪电、倒下的树、活塞推着的方块。它们不是方块实体，也不在 `entity-sync` 的生物、掉落物里，客户端现在直接读同进程的 `Level`，连到服务器上就看不见（地形 2026-12-27 04:20 报的缺口，用户要求联机 08:00 前做完）。

## What Changes

- 给它们发编号，和生物走同样的实体包：`add_entity`、移动、`set_entity_data`、`remove_entities`。
- 客户端 `replica.object` 收着，联机时放进影子的 `Level`，画面、准星照旧从那里读。
- 打、右键、选取展示框和盔甲架走包。
- 线上的实体编号每类多一位（乘 4 改成乘 8）。协议版本加一。
- 单人照旧直接读 `Level`，不变。

## Capabilities

### New Capabilities

- `world-objects-sync`：展示框、落沙这类东西怎样同步给联机的玩家。

### Modified Capabilities

无。

## Impact

`crates/sim/src/object.rs`、`crates/server/src/{sync/object,sync/entity,play}.rs`、`crates/client/src/{replica/object,predict/blocks}.rs`。

不做：沉浸工程的电线网（随那个模组）；飞着的烟花火箭（客户端现在就没有画它，火花和爆炸走表现包）。
