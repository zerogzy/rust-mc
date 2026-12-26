# commands-functions Specification

## Purpose

数据包里的函数文件：读取、函数标签、宏、`return`、`schedule`、每刻执行，照原版 26.3。命令本身见 `commands-core`。

## Requirements

### Requirement: 从哪里读

SHALL 先读装着的模组 jar 的 `data/<命名空间>/function/**.mcfunction`，再读世界存档目录 `datapacks/` 里的目录和 zip，按名字的次序；没有 `pack.mcmeta` 的跳过。同名的函数后读的盖掉先读的。函数标签 `data/<命名空间>/tags/function/**.json` SHALL 合并，`replace` 是 true 时清掉前面的。`reload` 命令 SHALL 重新读一遍。

#### Scenario: 目录和 zip

- **WHEN** `datapacks/` 里有目录 `a`（函数 `t:f` 和 `t:sub/g`）、zip `b.zip`（函数 `t:f`）、没有 `pack.mcmeta` 的目录 `c`
- **THEN** 有 `t:f` 和 `t:sub/g`，`t:f` 是 `b.zip` 里的；`c` 里的没有

#### Scenario: 标签合并

- **WHEN** 包 `a` 的 `#t:x` 是 `["t:one"]`，包 `b` 的是 `["t:two"]`，执行 `function #t:x`；再把 `b` 的加上 `"replace": true` 后 `reload`，再执行
- **THEN** 第一次跑了 `one`、`two`；第二次只跑了 `two`

#### Scenario: 重新读

- **WHEN** 改了 `datapacks/` 里的一个函数文件，执行 `reload`，再执行这个函数
- **THEN** 跑的是改过的

### Requirement: 函数文件的写法

照 `CommandFunction.fromLines`。空行和 `#` 开头的行 SHALL 跳过；行尾 `\` 接下一行；`/` 开头的行报错。任何一行解析不过时，这个函数 SHALL 整个不载入，写一条含有函数名、行号的日志，别的函数照常。

#### Scenario: 注释和续行

- **WHEN** 函数是 `# c`、空行、`  setblock 0 70 0 \`、`  stone`
- **THEN** 执行后 (0, 70, 0) 是石头

#### Scenario: 有一行写错

- **WHEN** 函数 `t:bad` 第 1 行对、第 2 行是 `setblok 0 0 0 stone`，`t:good` 都对
- **THEN** 没有 `t:bad`，日志里有 `t:bad` 和 2；`t:good` 能执行

### Requirement: 执行函数

照 `FunctionCommand` 和执行队列。`function` SHALL 按次序执行每一行，某行失败不影响后面；函数里的反馈不显示；从聊天栏执行时反馈 `commands.function.scheduled.single`。函数可以调函数，被调的跑完才接着跑。一次最多执行 65536 条，超过就停。

#### Scenario: 次序

- **WHEN** 函数 `t:a` 是 `data modify storage x:y l append value 1`、`function t:b`、`data modify storage x:y l append value 3`，`t:b` 追加 2
- **THEN** `l` 是 `[1,2,3]`

#### Scenario: 中间一行失败

- **WHEN** 函数三行，第二行是 `kill @e[type=cow]`（没有牛）
- **THEN** 第一行和第三行都执行了，聊天栏没有报错

#### Scenario: 死循环

- **WHEN** 函数 `t:r` 是 `scoreboard players add n t 1`、`function t:r`
- **THEN** 执行会停下来，`n` 大于 1000 且不超过 65536

#### Scenario: 没有这个函数

- **WHEN** 执行 `function t:nope` 和 `function #t:nope`
- **THEN** 分别报 `arguments.function.unknown`、`commands.function.scheduled.no_functions`（原版的 `getTag` 对没有的标签给空列表）

### Requirement: return

照 `ReturnCommand`。`return <数>` SHALL 结束这个函数并以这个数为结果，`return fail` 以失败结束，`return run <命令>` 以那条命令的结果结束。函数没有 `return` 时没有结果。

#### Scenario: 提前结束

- **WHEN** 函数是 `return 7`、`setblock 0 70 0 stone`，执行 `execute store result score n t run function t:f`
- **THEN** `n` 是 7，方块没有变

#### Scenario: return run

- **WHEN** 函数是 `return run scoreboard players get a t`（`a` 是 9）、`setblock 0 70 0 stone`
- **THEN** 结果是 9，方块没有变

#### Scenario: 条件里的函数

- **WHEN** `t:yes` 是 `return 1`，`t:no` 是 `return fail`，执行 `execute if function t:yes run say y`、`execute if function t:no run say n`、`execute unless function t:no run say u`
- **THEN** 聊天栏有 `y` 和 `u` 两行，没有 `n`

### Requirement: 宏

照 `MacroFunction`、`StringTemplate`。`$` 开头的行里 `$(名字)` SHALL 换成参数；参数来自 `function <名字> {…}` 或 `with storage <id> [路径]`。缺参数、没给参数、代入后解析不过时报 `commands.function.instantiationFailure`，函数一行都不执行。小数最多写 15 位小数、不带后缀，字符串不带引号。

#### Scenario: 代入

- **WHEN** 函数是 `$setblock $(x) 70 0 $(b)`，执行 `function t:m {x:3,b:"stone"}`；存储 `x:y` 是 `{p:{x:4.0d,b:"dirt"}}`，执行 `function t:m with storage x:y p`
- **THEN** (3, 70, 0) 是石头，(4, 70, 0) 是泥土

#### Scenario: 缺参数

- **WHEN** 执行 `function t:m {x:3}` 和 `function t:m`
- **THEN** 都报 `commands.function.instantiationFailure`，世界没有变

### Requirement: 载入和每刻

照 `ServerFunctionManager.tick`。世界载入后和 `reload` 后的第一刻 SHALL 先跑一次 `#minecraft:load` 里的函数，再每刻跑 `#minecraft:tick` 里的函数。执行者是服务器：没有实体，位置在世界重生点，权限 2 级，不显示反馈。

#### Scenario: 每刻跑

- **WHEN** `#minecraft:load` 是 `t:init`（建记分项 `t`、把 `n` 设成 0），`#minecraft:tick` 是 `t:tick`（`n` 加 1），过 5 刻
- **THEN** `n` 是 5；`reload` 后再过 2 刻是 2

#### Scenario: 游戏里每刻跑

- **WHEN** 客户端打开的世界的 `datapacks/` 里有这样的数据包，游戏走 5 刻
- **THEN** `n` 是 5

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

### Requirement: 缺口清单

函数库 SHALL 能给出每个函数用到了哪些引擎没有的东西；载入时每个有缺的函数写一条警告。

#### Scenario: 列出缺的

- **WHEN** 函数 `t:f` 有 `summon zombie ~ ~ ~` 和 `loot spawn ~ ~ ~ loot a:b`，`t:g` 没有缺的
- **THEN** 清单里 `t:f` 有两样，没有 `t:g`

#### Scenario: Factory Mechanics

- **WHEN** 载入 Factory Mechanics 1.0.1 的 jar
- **THEN** 196 个函数文件全部解析得过；清单列出有缺的函数各缺什么
