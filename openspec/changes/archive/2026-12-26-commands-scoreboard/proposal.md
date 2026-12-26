## Why

记分板现在只有数：显示位置记住了但不画，数字格式、分数的显示名执行到就报错，`health`、`totalKillCount` 这些准则的分数不会自己变。`team`、`teammsg`（`tm`）、`trigger` 三条命令没有。`time` 缺 `pause`、`resume`、`rate`、`of`。`random` 带序列名时抽出来的数和原版不同，排期函数在一刻里跑得比原版早。这一批把它们补齐。

## What Changes

- 记分板：侧边栏画出来；`objectives modify … numberformat`、`players display name|numberformat`；只读准则和计数准则的分数跟着游戏变，只读的不能用命令改。
- 队伍：`team` 全部子命令，名字带前缀、后缀、颜色，选择器 `team=` 起作用，生物之间的碰撞和同队不互相攻击照队伍算，随存档。
- `teammsg`（`tm`）、`trigger`。
- `time pause|resume|rate|of`，末地的钟单独走。
- `random` 带序列名和原版同一个种子抽出同样的数。
- 排期函数挪到原版的位置：天气和时钟之后、方块的计划刻之前。
- 文字组件保留每一段各自的颜色（侧边栏、队伍的前后缀要用）。

## Capabilities

### New Capabilities

- `commands-scoreboard`：记分板的画面和数字格式、自己会变的准则、队伍、`teammsg`、`trigger`。

### Modified Capabilities

- `commands-core`：「记分板」「目标选择器」「改世界的命令」跟着改。
- `commands-functions`：「schedule」写明在一刻里的位置。

## Impact

- `crates/sim/src/commands/`：新文件 `team.rs`、`clock.rs`、`cmd/{team,teammsg,trigger}.rs`；`scoreboard.rs`、`component.rs`、`cmd/{scoreboard,time,random}.rs`、`entity.rs`、`selector.rs`、`mod.rs` 跟着改。
- `crates/sim/src/mob/`：碰撞和找目标时看队伍。
- `crates/levelgen/src/random.rs`：加按 128 位种子建随机源、取出和放回状态的方法。
- `crates/client`：新文件画侧边栏；每刻跑排期的位置。
- 存档：`commands` 里多 `teams`、`clocks`；`random` 的写法变了，旧存档的序列状态读不回来，从头抽。
- 不做：玩家列表和头顶的分数（要多人，记 `debt.md`）；统计类准则（引擎没有统计）仍列为缺。
