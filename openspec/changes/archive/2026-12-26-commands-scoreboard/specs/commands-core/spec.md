## MODIFIED Requirements

### Requirement: 记分板

照 `ScoreboardCommand`、`Scoreboard`。SHALL 有 `scoreboard objectives add|remove|list|modify|setdisplay` 和 `scoreboard players list|get|set|add|remove|reset|enable|operation`；分数属于名字，不要求有这个玩家；`*` 是所有有分数的。统计类的准则（引擎没有统计）能建，列为缺，分数不会自己变。`list`、`below_name` 两个显示位置记住但不画，列为缺。

#### Scenario: 建、改、读

- **WHEN** 执行 `scoreboard objectives add t dummy`、`scoreboard players set a t 5`、`scoreboard players add a t 3`、`scoreboard players remove a t 1`、`scoreboard players get a t`
- **THEN** 最后一条返回 7；再建一次 `t` 报 `commands.scoreboard.objectives.add.duplicate`

#### Scenario: 运算

- **WHEN** `a` 是 -7、`b` 是 2，依次对新的 `a` 执行 `scoreboard players operation a t <运算> b t`，运算是 `/=`、`%=`、`*=`、`<`、`>`、`><`
- **THEN** `a` 依次是 -4、1、-14、-7、2、2（`><` 后 `b` 是 -7）；除以 0 报 `arguments.operation.div0`

#### Scenario: 没有这个记分项、没有分数

- **WHEN** 执行 `scoreboard players set a nope 1` 和 `scoreboard players get nobody t`
- **THEN** 分别报 `arguments.objective.notFound`、`commands.scoreboard.players.get.null`

#### Scenario: 实体的分数

- **WHEN** 两头猪，执行 `scoreboard players set @e[type=pig] t 4`，再执行 `execute as @e[type=pig,limit=1] run scoreboard players add @s t 1`
- **THEN** 一头 5 分、一头 4 分

### Requirement: 目标选择器

照 `EntitySelectorParser`、`EntitySelectorOptions`。SHALL 支持 `@s`、`@p`、`@a`、`@r`、`@e`、`@n` 和玩家名，条件 `type`（可以是标签、可以取反）、`tag`、`distance`、`x`、`y`、`z`、`dx`、`dy`、`dz`、`scores`、`limit`、`sort`、`name`、`gamemode`、`level`、`team`、`x_rotation`、`y_rotation`。能重复和不能重复的条件照原版；写错时的语言键照原版。选不到时要目标的命令报 `argument.entity.notfound.entity` 或 `argument.entity.notfound.player`。

#### Scenario: 距离、个数、次序

- **WHEN** 猪在离玩家 2、5、9 格处，依次选 `@e[type=pig,distance=..6]`、`@e[type=pig,sort=furthest,limit=1]`、`@n[type=pig]`、`@e[type=pig,distance=4..6]`
- **THEN** 分别是 2 头、9 格那头、2 格那头、5 格那头

#### Scenario: 标签和取反

- **WHEN** 一头猪有标签 `a`，一头有 `a`、`b`，一头没有；依次选 `@e[type=pig,tag=a,tag=!b]`、`@e[type=pig,tag=]`、`@e[type=!pig,type=!player]`
- **THEN** 分别是第一头、第三头、没有

#### Scenario: 体积

- **WHEN** 猪站在 (3.5, 64, 3.5) 和 (8.5, 64, 3.5)，选 `@e[type=pig,x=2,y=64,z=2,dx=3,dy=1,dz=3]`
- **THEN** 只有前一头

#### Scenario: 分数条件

- **WHEN** 玩家的 `t` 是 5，选 `@a[scores={t=3..}]` 和 `@a[scores={t=..4}]`
- **THEN** 选到玩家；选不到

#### Scenario: 模式

- **WHEN** 玩家是生存模式，选 `@a[gamemode=survival]` 和 `@a[gamemode=!survival]`
- **THEN** 选到玩家；选不到

#### Scenario: 写错

- **WHEN** 依次用 `@x`、`@e[foo=1]`、`@e[limit=0]`、`@e[type=pig,type=cow]`、`@e[type=pig` 执行 `kill`
- **THEN** 分别报 `argument.entity.selector.unknown`、`argument.entity.options.unknown`、`argument.entity.options.limit.toosmall`、`argument.entity.options.inapplicable`、`argument.entity.options.unterminated`

#### Scenario: 队伍条件

- **WHEN** 没有队伍，执行 `execute if entity @a[team=]` 和 `execute if entity @a[team=r]`
- **THEN** 前一条选到玩家，后一条选不到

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
