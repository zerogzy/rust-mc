## MODIFIED Requirements

### Requirement: schedule

照 `ScheduleCommand`、`TimerQueue`。`schedule function <函数或标签> <时间> [append|replace]` SHALL 在那么多刻以后执行，默认 `replace`（去掉已经排着的同名的）；`schedule clear` 去掉。时间 0 报 `commands.schedule.same_tick`，宏函数报 `commands.schedule.macro`。到点的函数 SHALL 在这一刻的时间和天气推进之后、方块的计划刻之前跑，在 `#minecraft:tick` 之后。

#### Scenario: 到点执行

- **WHEN** 执行 `schedule function t:f 1s`（`t:f` 把 `n` 加 1），过 19 刻，再过 1 刻
- **THEN** `n` 先是 0，再是 1，之后不再变

#### Scenario: 替换和追加

- **WHEN** 执行两次 `schedule function t:f 10t`，过 10 刻；再执行两次 `schedule function t:f 10t append`，后一次在前一次的下一刻，过 11 刻
- **THEN** `n` 先是 1，再是 3

#### Scenario: 清掉

- **WHEN** 排了 `t:f` 后执行 `schedule clear t:f`，再执行一次
- **THEN** 第一次返回 1，`t:f` 不会跑；第二次报 `commands.schedule.cleared.failure`

#### Scenario: 在一刻里的位置

- **WHEN** `#minecraft:tick` 的函数每刻把时刻记进 `a`，排期的函数把时刻记进 `b`，并放一个这一刻就该动的计划刻方块
- **THEN** 同一刻里 `b` 是推进以后的时刻，那个方块在排期的函数跑完以后才动
