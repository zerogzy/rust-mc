## Why

`experience`（`xp`）是原版命令里最后一条没有的单人命令。引擎没有经验：进度的经验奖励先记着没给，`xp`、`level` 两个准则恒为 0，屏幕下方没有经验条。

## What Changes

- 玩家有经验：等级、这一级的进度、总数、分数，算法照原版，随存档；死了清零，`keep_inventory` 开着或者旁观时留着。
- `experience`、`xp` 命令：`add`、`set`、`query`。
- 屏幕下方的经验条和等级数字，生存模式才有；升到 5 的倍数级响一声。
- 死亡界面显示分数。
- 进度的经验奖励真的给；准则 `xp`、`level` 跟着变；NBT 的 `XpLevel`、`XpP`、`XpTotal`、`Score` 是真的数。

## Capabilities

### New Capabilities

- `player-experience`：玩家的经验、经验条、`experience` 命令。

### Modified Capabilities

- `advancements`：加「经验奖励」。
- `commands-scoreboard`：加「经验的准则」。

## Impact

- `crates/sim`：新文件 `experience.rs`、`commands/cmd/experience.rs`；`criteria.rs`、`entity_nbt.rs`、发奖励的地方。
- `crates/game`：重生。`crates/client`：HUD、存档。
- 不做：经验球（挖矿、杀生物、烧炼、繁殖、钓鱼给经验），所以平常玩不会涨经验，只有命令和进度给。附魔台、铁砧花经验归内容取舍去掉的附魔。记 `debt.md`。
