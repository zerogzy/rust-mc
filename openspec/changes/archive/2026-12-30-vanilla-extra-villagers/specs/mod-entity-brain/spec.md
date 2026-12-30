# mod-entity-brain Specification

## ADDED Requirements

### Requirement: 记忆

登记了 `Brain` 的生物 SHALL 有一份记忆（照 `Brain`、`MemoryModuleType`）：只有感应器、行为用到的类型才存得进去，别的写了没有效果；能带剩余刻数，到时自己没掉；空的列表等于没有。记着的生物不在世界里了 SHALL 等于没有这条记忆；玩家走了，编号给了下一个人，SHALL NOT 算到那个人头上。

#### Scenario: 到时间忘掉

- **WHEN** 记一条剩余 5 刻的记忆，走 10 刻
- **THEN** 第 4 刻还在，第 10 刻没有了

#### Scenario: 没登记的类型

- **WHEN** 往一只生物里写它的感应器和行为都没用到的记忆类型
- **THEN** 查不到这条记忆

#### Scenario: 空的列表

- **WHEN** 一条记忆是有一项的列表，再写进空的列表
- **THEN** 查这条记忆是没有

#### Scenario: 记着的生物没了

- **WHEN** 一只生物记着另一只，另一只被移除，再走 1 刻
- **THEN** 查这条记忆是没有

#### Scenario: 编号给了别人

- **WHEN** 一只生物记着一个玩家，玩家走了，生物走刻之前另一个人进来，编号和他一样
- **THEN** 查这条记忆是没有

### Requirement: 感应器

感应器 SHALL 按自己的间隔更新记忆，第一次在 0 到间隔之间随机错开（照 `Sensor`），默认间隔 20 刻。

#### Scenario: 按间隔更新

- **WHEN** 一只生物带一个间隔 20 刻的感应器，走 200 刻
- **THEN** 它更新了 10 次，相邻两次都隔 20 刻

#### Scenario: 隐身的玩家

- **WHEN** 跟随范围 16 的生物看得见 12 格外的玩家，玩家隐身了、身上什么也没穿，走 20 刻
- **THEN** 记忆 `nearest_visible_player` 没有了，`nearest_players` 里还有他

#### Scenario: 先挨打后摔伤

- **WHEN** 一只生物被另一只打了，感应器还没更新又受到不是谁打的伤害，走 20 刻
- **THEN** 记忆 `hurt_by` 是后一次，`hurt_by_entity` 没有

### Requirement: 行为

每刻 SHALL 按这个先后走（照 `Brain.tick`）：过期的记忆、感应器、试着开始没在跑的行为（优先级数字小的先，只看激活的活动）、走正在跑的行为。行为开始要记忆条件和自己的条件都满足；跑到时长或不能继续时停。

#### Scenario: 记忆条件不满足

- **WHEN** 一个行为要求记忆 A 有、记忆 B 没有，两条都有
- **THEN** 它不开始；去掉 B 以后下一刻开始

#### Scenario: 时长到了

- **WHEN** 一个行为的时长固定是 60 刻，一直能继续
- **THEN** 开始的那一刻算第 0 刻，第 60 刻还在跑，第 61 刻停

#### Scenario: 前面的先改了记忆

- **WHEN** 优先级 0 的行为开始时写记忆 A，优先级 1 的行为要求 A 没有
- **THEN** 同一刻里后一个不开始

#### Scenario: 跑到一半重新建

- **WHEN** 一个行为正在跑，另一个行为里把整个 `Brain` 重新建了（照 `Villager.refreshBrain`）
- **THEN** 同一刻里正在跑的停了，能存的记忆还在

### Requirement: 一组行为

SHALL 能把几个行为组成一组（照 `GateBehavior`、`RunOne`、`TriggerGate`）：按次序或者按权重打乱，只开始一个或者全部试一遍；组停下时能清掉指定的记忆。

#### Scenario: 只跑一个

- **WHEN** 一组"按次序、只跑一个"里第一个不能开始，第二、第三个能
- **THEN** 只有第二个在跑

#### Scenario: 全部试一遍

- **WHEN** 一组"按次序、全部试一遍"里第二个不能开始，第一、第三个能
- **THEN** 第一、第三个都在跑

#### Scenario: 按权重

- **WHEN** 一组"打乱、只跑一个"里两个都能开始，权重是 9 和 1，试 1000 次
- **THEN** 权重 9 的那个开始的次数在 850 到 950 之间

#### Scenario: 停下时清记忆

- **WHEN** 一组登记了停下时清掉记忆 A，它里面的行为都停了
- **THEN** 记忆 A 没有了

### Requirement: 活动和作息

行为 SHALL 分在活动里，核心活动一直激活，其余同一时间只有一个。活动要求的记忆不满足时 SHALL 换成默认的 `idle`。作息 SHALL 照官方 jar 的 `timeline/villager_schedule.json`：成年的 10 刻起 `idle`、2000 刻起 `work`、9000 刻起 `meet`、11000 刻起 `idle`、12000 刻起 `rest`；小的 10 刻起 `idle`、3000 刻起 `play`、6000 刻起 `idle`、10000 刻起 `play`、12000 刻起 `rest`。

#### Scenario: 作息表

- **WHEN** 按成年的作息查第 5、10、2000、9000、11000、12000、23999 刻
- **THEN** 依次是 `rest`、`idle`、`work`、`meet`、`idle`、`rest`、`rest`

#### Scenario: 要求不满足

- **WHEN** 活动 `work` 要求有记忆 `job_site`，作息到了 `work`，没有这条记忆
- **THEN** 激活的是 `idle`

### Requirement: 走向目标和看着目标

SHALL 有照原版的 `MoveToTargetSink` 和 `LookAtTargetSink`：记忆 `walk_target` 有的时候找路走过去，离它的曼哈顿距离不超过要求的就算到，到了、走不动了清掉；记忆 `look_target` 有的时候头转过去。

#### Scenario: 走到了

- **WHEN** 平地上给一只生物记下 10 格外的 `walk_target`，要求走到 1 格以内
- **THEN** 200 刻里走到离它曼哈顿距离不超过 1 的地方，记忆 `walk_target` 清掉了

#### Scenario: 够不着

- **WHEN** 目标在四面围死的石头屋子里
- **THEN** 记下了 `cant_reach_walk_target_since`

#### Scenario: 头转过去

- **WHEN** 一只生物朝向离正东 60 度，给它记下正东 10 格外的 `look_target`，走 20 刻
- **THEN** 它的头朝着正东，差不到 1 度

#### Scenario: 走不动了

- **WHEN** 一只生物正走向 10 格外，每一刻都被放回原处
- **THEN** 走了 100 刻时还在走，120 刻以内停下，记忆 `walk_target` 清掉了

#### Scenario: 路上放了方块

- **WHEN** 一只生物正走向 14 格外，走了 5 刻时一堵墙横在路上，两头绕得过去
- **THEN** 30 刻以内记忆 `path` 换成绕过墙的，它走到了目标

#### Scenario: 停着时放了方块

- **WHEN** 一只生物正走向 14 格外，这时生物全停下（没有玩家在、冻结），一堵墙横在路上，再继续走
- **THEN** 30 刻以内记忆 `path` 换成绕过墙的

#### Scenario: 走远时放了方块

- **WHEN** 一只生物正走向 14 格外，玩家走远了它停在原地，这时一堵墙横在路上，玩家再回来
- **THEN** 30 刻以内记忆 `path` 换成绕过墙的

### Requirement: 随生物存档

标了能存的记忆 SHALL 随生物存档，写法照原版的 `Brain` 标签，剩余刻数一起存；没标的不存。没有这一项的旧存档 SHALL 照常读。认不得的记忆类型、位置在世界外面的 SHALL 跳过，别的记忆 SHALL NOT 丢。

#### Scenario: 存了再读

- **WHEN** 一只生物有一条能存的记忆（剩余 100 刻）、一条不能存的，存档再读档
- **THEN** 前一条还在，剩余 100 刻；后一条没有了

#### Scenario: 第一刻之前写记忆

- **WHEN** 带着能存的记忆的生物刚放进世界，第一刻之前挨了打，挨打时写了另一条记忆
- **THEN** 走 1 刻以后两条都在

#### Scenario: 认不得的记忆

- **WHEN** 存档里一只生物的记忆除了认得的一条，还有一条类型认不得的，读档
- **THEN** 认得的那条还在

#### Scenario: 记着的位置坏了

- **WHEN** 存档里记着的位置是 `[0, 2147483647, 0]`
- **THEN** 当作读不出来，和认不得的一样跳过

#### Scenario: 旧存档的生物

- **WHEN** 读一份生物记录里没有 `Brain` 的存档
- **THEN** 读得出来，生物在，记忆是空的
