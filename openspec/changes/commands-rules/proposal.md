# commands-rules

## Why

用户 2026-12-26 要求把原版 26.3 的命令做全（`docs/冲刺.md`「续期」）。`cmd/mod.rs` 的 `UNDONE` 里还有 67 个名字只认开头、执行就报错。这个变更做其中管"世界规则"的 7 条。它们要用的系统（游戏规则、难度、默认模式、刻速、强制的重生点）引擎都没有，照原版把规则和存档一起做出来。

## What Changes

- 新增游戏规则表：原版 26.3 默认特性下的全部规则（名字、类型、默认值、取值范围从原版源码导出），存进存档。引擎有对应功能的规则起作用，没有对应功能的只能查、能改、能存。
- 新增难度（和平、简单、普通、困难），默认普通，存进存档。影响饥饿掉血、和平回血、生物打玩家的伤害、敌对生物的生成和清除。
- 新增刻速：每秒几刻、冻结、冻结时走几刻、冲刺。不存档（原版也不存）。
- 新增世界的默认游戏模式，存进存档。
- 世界出生点带朝向，可以用命令改；玩家的重生点可以用命令强制设在不是床的地方。
- 新命令：`gamerule`、`difficulty`、`defaultgamemode`、`setworldspawn`、`spawnpoint`、`seed`、`tick`，语法、权限、反馈和报错的语言键、返回值照原版；从 `UNDONE` 删掉这 7 个名字。
- 不做：没有对应功能的规则的效果（逐条列进 `debt.md`）；冒险模式；主世界以外的维度。

## Capabilities

### New Capabilities

- `commands-world-rules`: 游戏规则、难度、默认游戏模式、刻速、世界出生点和玩家重生点的规则与存档，以及改它们的 7 条命令。

### Modified Capabilities

无。`commands-core` 这三天只有命令乙改；它「引擎没有的内容」那条场景里举的命令名如果是这 7 个之一，留言给命令乙。

## Impact

- `crates/sim`：新文件 `gamerules.rs`（规则表、难度）、`tickrate.rs`、`commands/cmd/rules.rs`；`Level` 多几个字段；各条规则起作用的地方各加一个判断（`grow.rs`、`weather.rs`、`fluid.rs`、`vitals.rs`、`level.rs`、`mob/`、`commands/exec.rs` 等）。
- `crates/game`：死亡掉落、重生、出生点半径、生物伤害结算、时间推进读规则；重生点多"强制"。
- `crates/client`：每帧跑几刻看刻速；存档多一项；死亡界面看 `immediate_respawn`；死亡消息进聊天栏。
- `tools/命令导出/gamerules.py`、`crates/sim/data/gamerules.txt`。
- 存档：`world.json` 多一项 `game_rules`，没有这一项的旧存档读成默认值；玩家数据的重生点多"强制"和俯仰角。新存档给旧程序读会丢掉这些。
- 默认值下玩家看不到变化：难度默认普通，规则默认值就是引擎现在写死的行为。
