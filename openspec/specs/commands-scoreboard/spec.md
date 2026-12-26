# commands-scoreboard Specification

## Purpose

记分板看得见的部分和队伍：侧边栏、数字格式、分数的显示名，自己会变的准则，`team`、`teammsg`、`trigger` 三条命令，队伍对名字、碰撞和生物找目标的作用。

## Requirements

### Requirement: 侧边栏

照 `Hud.displayScoreboardSidebar`。`scoreboard objectives setdisplay sidebar <记分项>` 之后，屏幕右侧中间 SHALL 画出标题和各行分数：从大到小，同分按名字，最多 15 行，名字以 `#` 开头的不画。玩家在有颜色的队伍里、而且 `sidebar.team.<颜色>` 设了记分项时 SHALL 画那一个。

#### Scenario: 次序和隐藏的名字

- **WHEN** `t` 有 `b` 3 分、`a` 3 分、`c` 9 分、`#hidden` 5 分，设到侧边栏
- **THEN** 行依次是 `c` 9、`a` 3、`b` 3，标题是 `t` 的显示名

#### Scenario: 最多 15 行

- **WHEN** 有 20 个名字，分数 1 到 20
- **THEN** 画 15 行，最后一行是 6 分

#### Scenario: 队伍的侧边栏

- **WHEN** `sidebar` 是 `t`、`sidebar.team.red` 是 `u`，玩家加入红色的队伍，再离开
- **THEN** 先画 `u`，再画 `t`

#### Scenario: 没有设

- **WHEN** 执行 `scoreboard objectives setdisplay sidebar` 清掉
- **THEN** 什么都不画；再清一次报 `commands.scoreboard.objectives.display.alreadyEmpty`

### Requirement: 数字格式和显示名

照 `ScoreboardCommand.addNumberFormats`、`setScoreDisplay`。SHALL 有 `objectives modify <记分项> numberformat [blank|fixed <文字>|styled <样式>]` 和 `players display name|numberformat <目标> <记分项> …`；分数自己的格式盖过记分项的，不写格式是清掉。

#### Scenario: 记分项的格式

- **WHEN** 对 `t` 依次设 `fixed "x"`、`blank`、`styled {color:"gold"}`、不写
- **THEN** 侧边栏上 7 分依次显示 `x`、空、金色的 `7`、红色的 `7`；反馈依次是三次 `…objectiveFormat.set` 和一次 `…objectiveFormat.clear`，返回 0

#### Scenario: 分数自己的

- **WHEN** `t` 是 `blank`，执行 `scoreboard players display numberformat a t fixed "y"`、`scoreboard players display name a t {"text":"甲","color":"aqua"}`
- **THEN** `a` 那行是青色的 `甲` 和 `y`，别的行没有数字；都返回 1

### Requirement: 自己会变的准则

照 `ServerPlayer.doTick`、`Entity.awardKillScore`。准则是 `health`、`food`、`air`、`armor`、`xp`、`level` 的记分项 SHALL 在玩家的值变了的那一刻更新，命令改不了；`deathCount`、`totalKillCount`、`playerKillCount`、`teamkill.<颜色>`、`killedByTeam.<颜色>` SHALL 在死亡和击杀时加一。

#### Scenario: 血

- **WHEN** 建准则是 `health` 的 `h`，玩家从 20 掉到 13.5，过一刻
- **THEN** 玩家的 `h` 是 14；`scoreboard players set <玩家> h 1` 报 `arguments.objective.readonly`

#### Scenario: 击杀和死亡

- **WHEN** 建 `totalKillCount` 的 `k`、`deathCount` 的 `d`，玩家打死两头猪，一头猪自己摔死，玩家再死一次
- **THEN** 玩家的 `k` 是 2，`d` 是 1

### Requirement: 队伍

照 `TeamCommand`、`PlayerTeam`。SHALL 有 `team list|add|remove|empty|join|leave|modify` 的全部子命令；一个名字只在一个队里；队伍随存档。带实体名字的反馈 SHALL 加上队伍的前缀和后缀。选择器 `team=<队>`、`team=`（没有队）、`team=!<队>` SHALL 按成员选。

#### Scenario: 建、加入、列

- **WHEN** 执行 `team add r`、`team join r`、`team join r a`、`team list r`、`team add r`
- **THEN** 依次返回 1、1、1、2，最后一条报 `commands.team.add.duplicate`

#### Scenario: 换队和离开

- **WHEN** 猪先加入 `r` 再加入 `b`，然后 `team leave @e[type=pig]`，再执行一次
- **THEN** 加入 `b` 后 `r` 没有成员；离开返回 1；再执行一次返回 0，反馈是 `commands.team.leave.success.multiple`、个数 0（原版没有报错的分支）

#### Scenario: 选项

- **WHEN** 对 `r` 执行 `team modify r color red` 两次、`team modify r friendlyFire true`、`team modify r collisionRule never`
- **THEN** 第一次返回 0，第二次报 `commands.team.option.color.unchanged`；友伤本来就开着，报 `…friendlyfire.alreadyEnabled`；最后一条返回 0

#### Scenario: 名字的前后缀

- **WHEN** `r` 的前缀是 `[红]`、后缀是 `!`，玩家在 `r` 里，执行 `say hi`
- **THEN** 聊天栏的名字是 `[红]Player!`；`@a[name=Player]` 仍选得到

#### Scenario: 选择器

- **WHEN** 两头猪一头在 `r`，执行 `execute if entity @e[type=pig,team=r]`、`…team=]`、`…team=!r]`
- **THEN** 都返回 1，前一条是在队里的那头，后两条是另一头

#### Scenario: 碰撞

- **WHEN** 两头猪站在同一格，都在 `collisionRule` 是 `never` 的队里，过 20 刻；另一对没有队
- **THEN** 前一对没有被推开，后一对推开了

#### Scenario: 存档

- **WHEN** 建队、加入玩家和猪、改颜色和前缀，存档再读
- **THEN** 队伍的全部设置和成员都在

### Requirement: 队伍消息

照 `TeamMsgCommand`。`teammsg <消息>`（`tm`）SHALL 发给同队的玩家和自己，任何人能用；不在队里报 `commands.teammsg.failed.noteam`。

#### Scenario: 发

- **WHEN** 玩家在 `r` 里，执行 `tm hi`；离开以后再执行
- **THEN** 聊天栏多一行 `chat.type.team.sent`，带队伍名、名字、`hi`，返回 1；再执行报 `commands.teammsg.failed.noteam`

### Requirement: 触发器

照 `TriggerCommand`。`trigger <记分项> [add|set <数>]` SHALL 任何人能用，只对准则是 `trigger`、已经用 `scoreboard players enable` 开了的分数起作用，用一次就锁上。

#### Scenario: 用一次

- **WHEN** 建 `trigger` 的 `g`，执行 `trigger g`；`enable` 以后执行 `trigger g`、`trigger g`；再 `enable`、`trigger g set 7`
- **THEN** 第一次报 `commands.trigger.failed.unprimed`；然后返回 1；再报 `…unprimed`；最后返回 7，分数是 7

#### Scenario: 准则不对

- **WHEN** 对 `dummy` 的记分项执行 `trigger`
- **THEN** 报 `commands.trigger.failed.invalid`

### Requirement: 经验的准则

准则 `xp`、`level` SHALL 照 `ServerPlayer.doTick` 跟着玩家的经验总数和等级变。

#### Scenario: 跟着变

- **WHEN** 建 `xp` 的 `x`、`level` 的 `l`，执行 `experience add @s 17`，过一刻
- **THEN** 玩家的 `x` 是 17，`l` 是 2
