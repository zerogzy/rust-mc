# 跑酷搬成模组

## Why

疾跑、蹬墙跳、翻滚这些动作和体力条是模组 ParCool（`parcool`）的，整块写在玩家物理和客户端里；按 Ctrl 趴下也是跟着它来的，占掉了原版的疾跑键。

## What Changes

- 模组接口加一个"玩家扩展"：挂在玩家身上的一份状态，移动的几个关口（输入、跳跃、边缘、爬、速度、摔落、姿势、眼高、每刻末尾、每帧）问它；没有时照原版。
- 模组接口加玩家模型的动作：在原版摆姿势之前、之后，转身体之前、之后各一个口子，加第一人称镜头的俯仰和翻滚。
- 新模组 `mods/parcool`：动作、体力、模型动画、镜头、体力条、声音、按键搬进去，默认不装。
- 底层改回原版：Ctrl 是疾跑键；没有趴下键，只在一格高的空间里自动趴下；`Keys` 里去掉跑酷的键。
- **BREAKING**：装上模组以后，默认键位照原件（趴下 C、疾跑左 Ctrl），以前是项目自己改的（趴下 Ctrl、疾跑 Z）。

## Capabilities

### New Capabilities

- `player-extension`：模组扩展玩家的移动和模型动作。
- `parcool`：跑酷。

## Impact

`crates/sim/src/player*`、`vitals.rs`、`crates/game`、`crates/client/src/{camera,options,player_model,parkour,fx,sound}.rs`、`gui/vitals.rs`、`crates/modapi`、`mods/parcool`。
