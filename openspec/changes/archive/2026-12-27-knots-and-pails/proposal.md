# 联机时点绳结和奶桶

## Why

联机时右键、打柱子上的绳结和牛肚子下的奶桶没有反应：两样东西都没有线上编号，客户端连包都不发；奶桶也没有放进客户端准星读的那份世界，准星指不到它。来自 `world-objects-sync` 的 debt.md 和「联机剩下的」第 3 条。

## What Changes

- 奶桶放进联机时准星读的那份世界；点它时发它自己的编号（已经有，和飞着的东西一起编）。
- 绳结在本项目里不是实体、没有编号。点它时发拴在上面的一只生物的编号，类别是新加的「绳结」；服务端从那只生物找到柱子。
- 服务端核对够不够得着，做法和展示框、盔甲架一样。
- 协议版本加一。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `world-objects-sync`：加一条需求「点绳结和奶桶走包」。

## Impact

`server/src/play.rs`、`server/src/sync/entity.rs`、`client/src/predict/blocks.rs`、`client/src/camera.rs`。单人不受影响。
