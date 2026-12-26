## Why

没有进度系统，`advancement` 命令也没有。数据包常拿进度当事件用：条件触发了，奖励里跑一个函数，函数再把进度收回去等下一次。试点数据包 Factory Mechanics 用它认出“玩家放了一个物品展示框”，现在这一步从来不发生。

## What Changes

- 从官方 jar、模组 jar 和数据包读 `advancement/`，写得不对的不载入并说明原因，照原版连成树。
- 每个玩家各有进度，随存档；重载数据包以后接着用。
- 玩家做的事触发条件：物品栏变了、用物品点方块、放方块、吃东西、打死和打伤生物、合成、学会配方、走进方块、每刻、每秒看一次位置等。引擎没有的事（交易、钓鱼、附魔、下界等）只认写法，不触发。
- 完成时给奖励：战利品表、配方、函数；在聊天栏说一声，右上角弹出提示。
- 新命令 `advancement`；选择器的 `advancements=`、玩家谓词的 `advancements` 起作用。

## Capabilities

### New Capabilities

- `advancements`：进度文件、树、触发、奖励、存档、提示，`advancement` 命令，选择器和谓词里的进度条件。

### Modified Capabilities

- `commands-core`：「引擎没有的内容」的例子不再用 `advancement`。

## Impact

- `crates/sim/src/commands/advancement/`：新目录，读文件、树、进度、触发器；`cmd/advancement.rs`：命令。`selector.rs`、`loot/predicate.rs` 接上进度条件，`function.rs` 载入时读进度。
- `crates/sim/src/level.rs`：多一个队列，玩家做了什么记在里面。`crates/sim/src/mob/`、`crates/game/src/`：各处动作往队列里记一条。
- `crates/client`：右上角的提示。
- 存档：玩家的命令数据多一项 `advancements`；旧存档读得了，里面没有进度。
- 带着官方 jar 的世界里，原版自己的进度也会完成、会在聊天栏说（规则 `show_advancement_messages` 能关）。原版就是这样。
- 不做：进度界面、经验奖励（引擎没有经验，`experience` 变更补上）、配方解锁的提示（记 `debt.md`）。
