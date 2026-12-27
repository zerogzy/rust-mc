# 联机时的轻松建造

## Why

联机时轻松建造的点击只当成平常的左右键，成片放置、粘贴、撤销都没有用：`Action::Build`、`Action::BuildHistory` 没有上行包。来自「联机剩下的」第 13 条。

## What Changes

- 点够了的一批、撤销、重做走可选的 `custom_payload` `effortless:build`，服务端照单人的规则核对、做、记历史。和枪一样在引擎里登记，等轻松建造搬成模组时一起挪走。
- 联机时客户端自己选点、出预览；提示、声音和复制用自己预演的结果，照原模组客户端那份 `BUILD_CLIENT`。方块和背包的改动由服务端发回来。
- 撤销、重做做没做成由服务端发 `effortless:reverted` 说。
- 协议版本不变：这两条是协商出来的通道。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `mod-payloads`：加一条需求「轻松建造的动作走消息」。

## Impact

`server/src/building.rs`（新）、`server/src/payloads.rs`、`server/src/level_server.rs`、`game/src/effortless/act.rs`、`client/src/camera.rs`、`client/src/effortless/mod.rs`、`client/src/replica/mod.rs`、`client/src/multiplayer/mod.rs`。单人的行为不变。
