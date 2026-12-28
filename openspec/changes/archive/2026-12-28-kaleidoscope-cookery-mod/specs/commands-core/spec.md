## MODIFIED Requirements

### Requirement: 改世界的命令

照 26.3 的同名命令。SHALL 有 `setblock`（`replace`、`destroy`、`keep`、`strict`）、`fill`（`replace [条件]`、`destroy`、`keep`、`outline`、`hollow`、`strict`，最多 32768 格）、`summon`、`kill`、`time set|add|query|pause|resume|rate|of <钟>`、`weather`、`random value|roll|reset`。改动 SHALL 当场生效，方块更新照引擎自己放方块那样发生。

#### Scenario: setblock

- **WHEN** 执行 `setblock 0 70 0 oak_log[axis=x]`，再执行一次，再执行 `setblock 0 70 0 stone keep`
- **THEN** 方块是横着的原木，返回 1；后两条都报 `commands.setblock.failed`

#### Scenario: fill 的几种方式

- **WHEN** 执行 `fill 0 70 0 4 74 4 stone hollow` 和 `fill 0 70 0 4 74 4 glass replace stone`
- **THEN** 都返回 98（中间本来就是空气，不算改了）；中间 3×3×3 是空气，外壳是玻璃；`fill 0 0 0 40 40 40 stone` 报 `commands.fill.toobig`

#### Scenario: 召唤和杀死

- **WHEN** 执行 `summon cow 3 64 3`、`kill @e[type=cow]`
- **THEN** 多一头牛，在 (3.5, 64, 3.5)；然后它死了，返回 1

#### Scenario: 杀死玩家

- **WHEN** 生存模式的玩家执行 `kill @s`
- **THEN** 玩家死了，死亡消息的键是 `death.attack.genericKill`

#### Scenario: 时间

- **WHEN** 时刻是 6000，执行 `time set 13000`、`time set noon`、`time add 1d`、`time query time`
- **THEN** 时刻依次是 13000、30000（走到下一个正午）、54000；最后一条返回 54000

#### Scenario: 天气

- **WHEN** 执行 `weather thunder 10s`，再执行 `weather clear`
- **THEN** 下雨打雷、还有 200 刻；然后晴

#### Scenario: 随机数

- **WHEN** 执行 `random value 3..5` 100 次，和 `random value 5..5`
- **THEN** 每次都在 3 到 5 之间，三个数都出现过；最后一条报 `commands.random.error.range_too_small`

#### Scenario: 停住和快慢

- **WHEN** 执行 `time pause`，过 20 刻，再 `time pause`；`time resume`、`time rate 0.5`，过 20 刻
- **THEN** 前 20 刻时刻不变，第二次 `time pause` 报 `commands.time.pause.already_paused`；后 20 刻走 10；世界时间（`time query gametime`）照走 40

#### Scenario: 末地的钟

- **WHEN** 执行 `time of minecraft:the_end set 100`、`time of minecraft:the_end set day`、`time of minecraft:nosuch pause`
- **THEN** 第一条返回 100，主世界的时刻不变；第二条报 `commands.time.no_time_marker_found`；第三条报 `argument.resource.not_found`

#### Scenario: 随机序列和原版一样

- **WHEN** 种子是 1 和 -7 的世界，各对两个序列名连抽 20 次 `random value 1..100 <序列>`，再 `random reset <序列> 5 false true` 后抽 20 次
- **THEN** 和官方 26.3 的 `RandomSequences` 导出的数逐个相同；中间存档再读，接着抽的数也相同
