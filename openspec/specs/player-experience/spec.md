# player-experience Specification

## Purpose

玩家的经验照原版 26.3：等级、这一级的进度、总数和分数怎么加减，怎么存、死了怎么算；`experience`（`xp`）命令；快捷栏上方的经验条和等级数字；死亡界面的分数。经验球的产生、拾取和经验修补见 `experience-orbs`。

## Requirements

### Requirement: 玩家的经验

玩家 SHALL 有等级、这一级的进度、总数、分数，照 `Player.giveExperiencePoints`、`giveExperienceLevels` 增减。升一级要的点数 SHALL 是：不到 15 级 7 + 2×等级，不到 30 级 37 + 5×(等级 − 15)，再往上 112 + 9×(等级 − 30)。SHALL 随存档。死了重生 SHALL 清零，`keep_inventory` 开着或者是旁观时 SHALL 留着。

#### Scenario: 加点数

- **WHEN** 从 0 开始加 7 点，再加 10 点
- **THEN** 先是 1 级、进度 0；再是 2 级、进度 1/11，总数 17

#### Scenario: 减到上一级

- **WHEN** 2 级、进度 0、总数 16，加 −5 点；再加 −1000 点
- **THEN** 先是 1 级、进度 4/9（单精度的误差以内）、总数 11；再是 0 级、进度 0、总数 0

#### Scenario: 升级的声音

- **WHEN** 进世界 200 刻后从 4 级加 1 级；5 刻后减 1 级再加 1 级；再过 101 刻加 5 级
- **THEN** 第一次响 `entity.player.levelup`，音量 0.125；第二次不响；第三次响，音量 0.25

#### Scenario: 重生

- **WHEN** 10 级的生存玩家死了重生；`keep_inventory` 开着再来一次
- **THEN** 第一次 0 级、分数 0；第二次还是 10 级

#### Scenario: 存和读

- **WHEN** 7 级、进度 0.4、总数 120、分数 33，存了再读
- **THEN** 四个数相等

### Requirement: experience 命令

`experience add|set <玩家> <数量> [points|levels]`、`experience query <玩家> points|levels` SHALL 照 `ExperienceCommand`，`xp` 是它的别名；不写单位是点数。

#### Scenario: 加和查

- **WHEN** 执行 `experience add @s 20`、`xp add @s 3 levels`、`experience query @s levels`、`experience query @s points`
- **THEN** 前两条返回 1，反馈是 `commands.experience.add.points.success.single`、`commands.experience.add.levels.success.single`；后两条返回 5、6（加等级不动进度，4/11 × 17 去掉小数）

#### Scenario: 设

- **WHEN** 执行 `experience set @s 10 levels`、`experience set @s 26 points`、`experience set @s 27 points`
- **THEN** 前两条返回 1，进度是 26/27；第三条报 `commands.experience.set.points.invalid`

#### Scenario: 写错的

- **WHEN** 执行 `experience set @s -1`、`experience query @s nosuch`、`experience add @e[type=pig] 1`
- **THEN** 都解析不过

#### Scenario: NBT

- **WHEN** 10 级、进度 0.5，执行 `data get entity @s XpLevel`、`data get entity @s XpP 100`
- **THEN** 返回 10、50

#### Scenario: 按等级选

- **WHEN** 玩家 10 级，执行 `execute if entity @a[level=10]`、`execute if entity @a[level=..9]`，再用条件是 `type_specific` 玩家 `level` 至少 10 的谓词执行 `execute if predicate`
- **THEN** 第一条成功，第二条失败，谓词成功

### Requirement: 经验条

生存模式 SHALL 在快捷栏上方画经验条，长度照进度；等级大于 0 时 SHALL 在条的上方居中画绿色带黑边的等级数字。创造和旁观 SHALL 都不画。和定位栏同一个位置：定位栏要画时，生存模式里经验的进度变了以后的 100 刻 SHALL 画经验条，别的时候 SHALL 画定位栏；刚进世界和刚重生后的第一次变不算；等级数字不受影响。

#### Scenario: 生存

- **WHEN** 生存模式，7 级、进度 0.5
- **THEN** 条的底图 182×5，亮的部分宽 91，左上角在 (宽/2 − 91, 高 − 29)；数字是 `7`

#### Scenario: 0 级和创造

- **WHEN** 0 级、进度 0；换成创造、7 级
- **THEN** 前一个只有底图，没有数字；后一个什么都没有

#### Scenario: 和定位栏同一个位置

- **WHEN** 有生物在发信号，生存模式，进过世界以后经验的进度又变了
- **THEN** 100 刻里画经验条，之后画定位栏；创造一直画定位栏；没有谁发信号时一直画经验条

### Requirement: 死亡界面的分数

死亡界面 SHALL 在死因下面居中写分数（`deathScreen.score.value`），数字是黄色。

#### Scenario: 分数

- **WHEN** 得过 33 分的玩家死了
- **THEN** 死亡界面有一行 `deathScreen.score.value`，数字是 33

### Requirement: 玩家死亡掉经验

玩家死的那一刻 SHALL 在他的位置掉经验球，一共 等级 × 7、最多 100 点（`Player.getBaseExperienceReward`），不管是谁打死的、规则 `mob_drops` 开不开。`keep_inventory` 开着或者是旁观时 SHALL 不掉。

#### Scenario: 按等级掉

- **WHEN** 10 级的生存玩家摔死；换成 30 级再来一次
- **THEN** 死的位置的经验球加起来先是 70 点，再是 100 点；重生后等级是 0

#### Scenario: 不掉

- **WHEN** `keep_inventory` 开着，10 级的玩家摔死；换成 0 级、`keep_inventory` 关着
- **THEN** 两次都没有经验球
