## Why

`entity-sync` 用 `move_entity_*` 发生物、掉落物的位移，发的是差值，走不可靠通道。真线路上丢一个，这只生物就一直偏着，最多 400 刻才纠正；头的朝向只在变了时发，丢了也一样。联机丙的 `remote-world` 一接上就会看到。

## What Changes

- 实体的位置、朝向改用 `entity_position_sync` 发：绝对位置，走可靠通道，和出现、消失、状态在同一条，先后不乱。
- 头的朝向放进实体状态（`set_entity_data`）里发。
- 包的登记不变，`net-protocol` 的场景不动；客户端照旧认 `move_entity_*`。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `embedded-server`：加一条需求，实体的位置丢包也不偏。

## Impact

- `crates/server/src/sync/entity.rs`、`item.rs`，`crates/client/src/replica/entity.rs`。
- 丢包时实体通道要等重传，画面上会停一下再追上，不会偏。每次挪动的包比差值多十几个字节。
