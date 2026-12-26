# net-packets-2：游戏阶段其余的包

## Why

`net-packets` 做了第一步必须的 89 种包。冲刺要把原版命令做全、把世界接进联机，记分板、队伍、boss 条、世界边界、难度和规则、刻速、命令树和补全、配方书、进度、转服这些都要能发给客户端，现在没有包。

## What Changes

- `crates/protocol/src/game/` 加三个文件：`scoreboard.rs`（记分板、队伍、boss 条、世界边界、路径点、玩家列表的页眉页脚）、`commands.rs`（命令树和补全、难度、规则、刻速、游戏模式、转服、对话框、带身份的聊天）、`recipes.rs`（配方、配方书、进度、统计、重载后的标签）；其余零碎的放 `misc.rs`。
- 一共 68 种包，名字和字段照 26.3，编码照 `net-packets` 的规矩。
- `ClientboundLightUpdatePacketData` 的编码给 `light_update` 共用。

不做的见 design.md「Non-Goals」。

## Capabilities

### Modified Capabilities

- `net-protocol`：加一条需求「其余的游戏包」。

## Impact

只有 `crates/protocol`。包表变长，两端是同一份代码，没有兼容问题。客户端和单人不受影响（`client` 不依赖 `protocol`）。
