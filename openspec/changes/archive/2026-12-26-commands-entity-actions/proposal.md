## Why

`damage`、`ride`、`rotate`、`swing`、`spectate`、`stopsound` 六条原版命令还没有。数据包用 `ride` 和 `Passengers` 把展示实体摞在一起做机器、做座位，用 `damage` 做自己的伤害，现在都做不了。

## What Changes

- 新命令 `damage`、`ride`、`rotate`、`swing`、`spectate`、`stopsound`，语法、反馈、报错、返回值照原版 26.3。
- 伤害种类照原版从 `damage_type/` 和它的标签读，数据包能加自己的；`damage` 能指定任何一种，护甲、难度、规则、击退、死亡消息照种类算。
- 任何实体能骑在任何实体上（玩家不能被骑）：每刻跟着走、随存档、坐骑没了就下来，玩家按潜行下来。`summon` 的 `Passengers` 召唤出骑着的实体，`data get entity` 读得到 `Passengers`。`execute on vehicle|passengers|controller` 认得这种骑着。
- 旁观者能附在一个实体上看，按潜行回来。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `commands-entities`：加伤害种类、`damage`、骑着的实体、`rotate`、`swing`、`spectate`。
- `commands-core`：加 `stopsound`。

## Impact

- `crates/sim/src/commands/`：新文件 `damage_type.rs`、`riding.rs`、`cmd/body.rs`（六条命令）；`cmd/on.rs`、`cmd/player.rs`（传送时下来）、`entity_nbt.rs`（`Passengers`）、`loot/`（多一种文件 `damage_type`）各接几行。`crates/sim/data/vanilla_damage_types.txt`：从官方 jar 导出。
- `crates/sim/src/vitals.rs`：`Cause` 多一种带着伤害种类的；`mob/mod.rs` 受伤时照种类的标签算。
- `crates/game`：玩家骑着、旁观时每刻的位置。`crates/client`、`crates/audio`：旁观的视角，按名字和类别停声音。
- 存档：命令数据多一项 `riding`；旧存档读得了。
- 不做：点实体进入旁观、生物挥手的画面（记 `debt.md`）。
