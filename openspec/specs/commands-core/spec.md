# commands-core Specification

## Purpose

原版 26.3 的命令：命令树、`execute`、目标选择器、命令存储、记分板、实体标签，以及作用在引擎已有东西上的命令。函数文件见 `commands-functions`。

## Requirements

### Requirement: 命令树

照 Brigadier 和 26.3 `Commands`。命令 SHALL 按字面量、参数、重定向、分叉解析；解析不通过时不执行，报错的语言键和位置照原版。每条命令 SHALL 按原版的权限等级限制，权限不够时当作没有这条命令。补全 SHALL 列出下一个词能用的字面量。

#### Scenario: 重定向

- **WHEN** 执行 `tp @s 10 70 10`
- **THEN** 和 `teleport @s 10 70 10` 一样，玩家到了 (10.5, 70, 10.5)

#### Scenario: 不认识的命令

- **WHEN** 执行 `nosuch 1`
- **THEN** 报 `command.unknown.command`，位置是 0

#### Scenario: 参数不对

- **WHEN** 执行 `setblock 0 70 0 minecraft:nosuch`
- **THEN** 报 `argument.block.id.invalid`，位置是 16，世界没有变

#### Scenario: 权限不够

- **WHEN** 用 `All` 等级执行 `setblock 0 70 0 stone`
- **THEN** 报 `command.unknown.command`

#### Scenario: 补全

- **WHEN** 对 `execute ` 和 `scoreboard players ` 求补全
- **THEN** 前者含有 `as`、`if`、`run`、`store`，后者含有 `set`、`operation`

### Requirement: execute 改执行者

照 `ExecuteCommand`。`as` SHALL 换执行者、不换位置，`at` SHALL 换位置和朝向，`positioned`、`rotated`、`facing`、`align`、`anchored`、`in` SHALL 改相应的一项；选到几个实体就分叉几次，一个都没有时不执行后面的，也不报错。

#### Scenario: 分叉

- **WHEN** 有 3 头猪，执行 `execute as @e[type=pig] run tag @s add x`
- **THEN** 3 头猪都有标签 `x`，得到 3 次结果

#### Scenario: as 不换位置

- **WHEN** 猪在 (20.5, 64, 20.5)，玩家在 (0.5, 64, 0.5)，先后执行 `execute as @e[type=pig] run setblock ~ 80 ~ stone` 和 `execute as @e[type=pig] at @s run setblock ~ 81 ~ stone`
- **THEN** 石头分别在 (0, 80, 0) 和 (20, 81, 20)

#### Scenario: 位置、对齐

- **WHEN** 执行 `execute positioned 5.7 90.2 -3.3 align xz run summon pig ~ ~ ~`
- **THEN** 猪在 (5, 90.2, -4)

#### Scenario: 朝向和局部坐标

- **WHEN** 执行 `execute positioned 0.0 100.0 0.0 rotated 0 0 run setblock ^ ^ ^3 stone` 和 `execute positioned 0.0 110.0 0.0 facing 10.0 110.0 0.0 run setblock ^ ^ ^3 stone`
- **THEN** 前一条的石头在 (0, 100, 3)，后一条的在 (3, 110, 0)（误差在一格边界上时按向下取整）

#### Scenario: 一个都没选到

- **WHEN** 没有猪，执行 `execute as @e[type=pig] run say hi`
- **THEN** 没有反馈，没有结果

### Requirement: execute 条件

`if`、`unless` SHALL 支持 `block`、`blocks`、`entity`、`score`、`data storage`、`function`、`loaded`、`dimension`、`biome`、`items entity|block`、`slots entity|block`、`predicate`。条件在行尾时 SHALL 作为命令执行：通过返回 1（`entity`、`data`、`blocks`、`items`、`slots` 返回数到的个数），不通过报 `commands.execute.conditional.fail`。`unless` 相反。`predicate` SHALL 认数据包里的 id，也认写在命令里的。

#### Scenario: 当场看到上一条命令的改动

- **WHEN** 同一个函数里先 `setblock 0 70 0 gold_block`，再 `execute if block 0 70 0 gold_block run setblock 0 71 0 stone`
- **THEN** (0, 71, 0) 是石头

#### Scenario: 方块状态和标签

- **WHEN** (0, 70, 0) 是朝北的 `furnace`，依次执行 `execute if block 0 70 0 furnace[facing=north]`、`…furnace[facing=south]`；(0, 71, 0) 是橡木原木，执行 `execute if block 0 71 0 #minecraft:logs`
- **THEN** 通过、不通过、通过

#### Scenario: 分数

- **WHEN** 假人 `a` 是 5、`b` 是 7，依次执行 `execute if score a t < b t`、`execute if score a t matches 6..`、`execute unless score nobody t matches 0..`
- **THEN** 通过、不通过、通过

#### Scenario: 行尾计数

- **WHEN** 有 3 头猪，执行 `execute if entity @e[type=pig]` 和 `execute unless entity @e[type=pig]`
- **THEN** 前者返回 3，反馈 `commands.execute.conditional.pass_count`；后者报 `commands.execute.conditional.fail_count`

#### Scenario: 主手物品

- **WHEN** 玩家主手拿着 3 个钻石，执行 `execute if items entity @s weapon.mainhand diamond`
- **THEN** 返回 3

#### Scenario: 箱子里的物品

- **WHEN** 箱子里有 5 个石头、2 个泥土，执行 `execute if items block 2 70 2 container.* stone`、`execute if items block 2 70 2 container.* *`、`execute if items block 0 60 0 container.* *`（那一格是石头）
- **THEN** 返回 5；返回 7；第三条报 `commands.item.source.not_a_container`

#### Scenario: 谓词

- **WHEN** 数据包有谓词 `t:wet`（`location_check`，流体是 `#minecraft:water`），在水里和空气里各执行一次 `execute if predicate t:wet`，再执行 `execute if predicate {type:"random_chance",chance:1}`
- **THEN** 通过、不通过、通过

### Requirement: execute store

`store result|success` SHALL 在后面的命令得到结果时把返回值或成败写进 `score` 或 `storage`（带类型和倍数）；命令失败时写 0；后面一个都没执行时不写。

#### Scenario: 存进记分板

- **WHEN** 执行 `execute store result score n t run fill 0 70 0 2 70 0 stone`，再执行 `execute store success score s t run setblock 0 70 0 stone`
- **THEN** `n` 是 3；第二条因为方块没变而失败，`s` 是 0

#### Scenario: 存进命令存储

- **WHEN** `a` 的分数是 7，执行 `execute store result storage x:y v.w double 0.5 run scoreboard players get a t`
- **THEN** 存储 `x:y` 是 `{v:{w:3.5d}}`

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

### Requirement: 命令存储和 NBT 文字

照 `SnbtGrammar`、`NbtPathArgument`、`DataCommands`。每个存储 SHALL 是一棵独立的 NBT 树；`data get|merge|remove|modify … storage` SHALL 支持 `set`、`merge`、`append`、`prepend`、`insert`，来源 `value`、`from storage`、`string storage`；路径支持键、下标、`[]`、`{…}` 条件。没有改变时报 `commands.data.merge.failed`。

#### Scenario: 数字后缀和转义

- **WHEN** 执行 `data merge storage x:y {a:1b,b:2s,c:3L,d:1.5f,e:2.5,f:true,g:'q"\'',h:[I;1,2],i:0x10}` 后读 `x:y`
- **THEN** 得到 `{a:1b,b:2s,c:3L,d:1.5f,e:2.5d,f:1b,g:'q"\'',h:[I;1,2],i:16}`

#### Scenario: 路径改写

- **WHEN** 存储是 `{l:[{id:1,n:5},{id:2,n:6}]}`，依次执行 `data modify storage x:y l[{id:2}].n set value 9`、`data modify storage x:y l append value {id:3}`、`data remove storage x:y l[0]`
- **THEN** 存储是 `{l:[{id:2,n:9},{id:3}]}`

#### Scenario: 从别处取

- **WHEN** 存储 `x:a` 是 `{s:"hello"}`，执行 `data modify storage x:b t set from storage x:a s` 和 `data modify storage x:b u set string storage x:a s 1 3`
- **THEN** `x:b` 是 `{t:"hello",u:"el"}`

#### Scenario: 读数

- **WHEN** 存储 `x:y` 是 `{v:2.7,l:[1,2,3],s:"abcd"}`，执行 `data get storage x:y v`、`… v 10`、`… l`、`… s`、`… nope`
- **THEN** 返回 2、27、3、4；最后一条报 `arguments.nbtpath.nothing_found`

#### Scenario: 没有改变

- **WHEN** 存储 `x:y` 是 `{a:1}`，执行 `data modify storage x:y a set value 1`
- **THEN** 报 `commands.data.merge.failed`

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

### Requirement: 实体标签

照 `TagCommand`。`tag <目标> add|remove|list` SHALL 改实体（玩家、生物、掉落物、命令实体）的标签；`summon` 的 NBT 里有 `Tags` 时 SHALL 带上；实体的 NBT 里的 `Tags` 就是这些标签。

#### Scenario: 加、减、列

- **WHEN** 对玩家执行 `tag @s add a`、再执行一次、`tag @s list`、`tag @s remove a`、再执行一次
- **THEN** 第一次返回 1，第二次报 `commands.tag.add.failed`，`list` 返回 1，第一次 `remove` 返回 1，第二次报 `commands.tag.remove.failed`

#### Scenario: 召唤时带标签

- **WHEN** 执行 `summon pig ~ ~ ~ {Tags:["m","n"]}`
- **THEN** 选 `@e[tag=m,tag=n]` 得到这头猪；`data get entity @e[tag=m,limit=1] Tags` 的反馈里是 `["m", "n"]`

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

- **WHEN** 有饱腹护盾效果的玩家执行 `kill @s`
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

### Requirement: 改玩家的命令

SHALL 有 `give`（物品可以带组件，超过 100 组报错，放不下的掉在脚下）、`clear`（可以带物品条件、个数，个数 0 只数不拿）、`tp`、`teleport`（到坐标、到实体、带朝向、`facing`）、`gamemode`、`effect give|clear`（玩家和生物）。引擎没有冒险模式：`gamemode adventure` 解析得过，列为缺。

#### Scenario: 给和清

- **WHEN** 空物品栏，执行 `give @s stone 70`、`clear @s stone 0`、`clear @s stone 10`、`clear @s dirt`
- **THEN** 有 70 个石头；返回 70；还剩 60 个；最后一条报 `clear.failed.single`

#### Scenario: 相对传送和朝向

- **WHEN** 玩家在 (0.5, 64, 0.5)，执行 `tp @s ~1 ~2 ~ 90 0`，再执行 `tp @s ~ ~ ~ facing 100.5 66 0.5`
- **THEN** 在 (1.5, 66, 0.5)、偏航 90；然后偏航是 -90

#### Scenario: 传送生物

- **WHEN** 执行 `tp @e[type=pig] @s`
- **THEN** 猪在玩家的位置

#### Scenario: 效果

- **WHEN** 执行 `effect give @s speed 10 1 true`、`effect clear @s speed`、`effect clear @s speed`
- **THEN** 有 200 刻的二级迅捷、不冒粒子；然后没有了；第三条报 `commands.effect.clear.specific.failed`

#### Scenario: 模式

- **WHEN** 玩家是生存模式，执行 `gamemode creative`，再执行一次
- **THEN** 变成创造模式，返回 1；第二次返回 0

### Requirement: 输出的命令

SHALL 有 `say`、`tellraw`、`title`（`title`、`subtitle`、`actionbar`、`times`、`clear`、`reset`）、`playsound`、`particle`。文字组件 SHALL 支持 `text`、`translate`、`with`、`score`、`selector`、`nbt` 配 `storage`、`extra`、`color`。声音超出能听到的距离时报 `commands.playsound.failed`。粒子的参数 SHALL 照原版的写法读，少了或写错报 `particle.invalidOptions`。

#### Scenario: 文字组件

- **WHEN** 玩家的 `t` 是 5，存储 `x:y` 是 `{n:"z"}`，执行 `tellraw @s ["a",{text:"b",color:"red"},{score:{name:"@s",objective:"t"}},{nbt:"n",storage:"x:y"},{selector:"@s"}]`
- **THEN** 聊天栏多一行 `ab5"z"Player`（没写 `interpret` 时字符串带引号），返回 1

#### Scenario: say

- **WHEN** 玩家执行 `say hello @s`
- **THEN** 聊天栏多一行 `[Player] hello Player`

#### Scenario: 标题

- **WHEN** 执行 `title @s times 5 20 5`、`title @s subtitle "s"`、`title @s title {text:"T"}`
- **THEN** 标题是 `T`、副标题是 `s`，淡入 5 刻、停 20 刻、淡出 5 刻；`title @s clear` 之后没有标题

#### Scenario: 声音和粒子

- **WHEN** 执行 `playsound minecraft:block.anvil.land block @s ~ ~ ~ 1 0.5`、`playsound minecraft:block.anvil.land block @s ~100 ~ ~`、`particle flame ~ ~1 ~ 0.1 0.2 0.3 0.05 10`
- **THEN** 第一条放出这个声音，音高 0.5；第二条报 `commands.playsound.failed`；第三条放出 10 个 `minecraft:flame`，散布和速度照参数

#### Scenario: 粒子的参数

- **WHEN** 执行 `particle block{block_state:"stone"} ~ ~ ~`、`particle item{item:"stone"} ~ ~ ~`，解析 `particle block ~ ~ ~`
- **THEN** 前两条放出石头的碎屑；第三条报 `particle.invalidOptions`

### Requirement: 引擎没有的内容

原版有、引擎没有的内容 SHALL 解析得过，并在解析结果里列为缺；原版也没有的 SHALL 照原版报错。执行到缺的内容时 SHALL 报错，说明缺什么。物品的组件 SHALL 原样带上，引擎用不上的也不算缺。

#### Scenario: 列为缺

- **WHEN** 解析 `summon zombie ~ ~ ~`、`give @s enchanted_book`、`setblock ~ ~ ~ grindstone`
- **THEN** 都解析得过，每条都列出缺的东西

#### Scenario: 执行时

- **WHEN** 执行 `give @s stone[custom_name="x"] 2` 和 `summon zombie ~ ~ ~`
- **THEN** 前一条给了 2 个叫 `x` 的石头；后一条失败，说明里有缺的东西

#### Scenario: 原版也没有

- **WHEN** 解析 `summon minecraft:nosuch`
- **THEN** 报 `argument.resource.not_found`

### Requirement: 聊天栏执行原版命令

聊天栏里 `/` 开头的一行，SHALL 先找模组注册的，再找原版命令。反馈和报错的显示方式同模组指令。补全 SHALL 含有原版命令。

#### Scenario: 从聊天栏执行

- **WHEN** 玩家在聊天栏发 `/setblock 0 70 0 stone`
- **THEN** 方块变成石头，聊天栏多一行 `commands.setblock.success` 的文字

#### Scenario: 模组指令优先

- **WHEN** 模组注册了 `/time`，玩家发 `/time`
- **THEN** 调的是模组的执行函数

#### Scenario: 补全含有原版命令

- **WHEN** 打开聊天栏，对空的指令和 `scoreboard` 之后求补全
- **THEN** 前者含有 `setblock`，后者含有 `objectives`、`players`

### Requirement: 命令数据随存档保存

记分板、实体标签、命令存储、排期的函数 SHALL 随世界保存，读档后照旧。没有这份数据的旧存档 SHALL 照常打开。

#### Scenario: 存了再读

- **WHEN** 两头猪中第二头有标签 `a`、5 分，存储 `x:y` 是 `{v:1b}`，排了一个 100 刻后的函数；保存后重新打开
- **THEN** 第二头猪的标签和分数还在、第一头没有，存储不变，函数还在排着

#### Scenario: 旧存档

- **WHEN** 打开没有命令数据的存档
- **THEN** 正常打开，记分板是空的

### Requirement: 允许作弊

每个世界 SHALL 记着允不允许作弊（照 `LevelSettings.allowCommands`）。单人游戏里，允许时玩家的命令权限 SHALL 是最高一级，不允许时 SHALL 是 0 级；原版命令和模组指令的执行、补全都看它。权限不够的命令 SHALL 当作没有：报 `command.unknown.command`，补全里不列。这一项 SHALL 写进存档；存档里没有时，按存档里玩家的游戏模式定：创造是允许，其余是不允许。

#### Scenario: 不允许时执行

- **WHEN** 不允许作弊的世界里，玩家发 `/setblock 0 70 0 stone`
- **THEN** 聊天栏出现 `command.unknown.command` 和指出位置的一行，都是红字，世界没有变

#### Scenario: 不允许时的补全

- **WHEN** 不允许作弊的世界里，对空的命令求补全
- **THEN** 没有 `setblock`、`gamemode`，有 0 级就能用的 `random`

#### Scenario: 不允许时的模组指令

- **WHEN** 模组注册了一条要 2 级、一条要 0 级的指令，玩家在不允许作弊的世界里各发一次
- **THEN** 前一条报 `command.unknown.command`，后一条照常执行

#### Scenario: 生存世界允许作弊

- **WHEN** 新建生存世界时打开了开关，进去发 `/setblock 0 70 0 stone`
- **THEN** 方块变成石头

#### Scenario: 存了再读

- **WHEN** 新建一个允许作弊的生存世界和一个不允许作弊的创造世界，各自保存、关掉、再打开
- **THEN** 前一个仍然允许，后一个仍然不允许

#### Scenario: 旧存档

- **WHEN** 打开没有这一项的旧存档，一个玩家是创造模式，一个是生存模式
- **THEN** 前一个允许，后一个不允许

### Requirement: 新建世界的作弊开关

新建世界界面的游戏页 SHALL 有“允许作弊”开关（`selectWorld.allowCommands`），在游戏模式下面。没有动过它时 SHALL 跟着游戏模式：创造是开，生存是关；动过以后 SHALL 不再跟着变。重新创建世界时 SHALL 带上原来那个世界的值。世界列表里，允许作弊的世界 SHALL 标出 `selectWorld.commands`。

#### Scenario: 没动过时跟着游戏模式

- **WHEN** 打开新建世界界面，看开关；再把游戏模式点成创造，再看
- **THEN** 先是关，后是开

#### Scenario: 动过以后不跟

- **WHEN** 生存模式下点一次开关，再把游戏模式点成创造、点回生存
- **THEN** 三次看都是开

#### Scenario: 建出来的世界

- **WHEN** 生存模式下点一次开关，点“创建新的世界”
- **THEN** 新世界是生存模式，允许作弊

#### Scenario: 重新创建

- **WHEN** 选中一个不允许作弊的创造世界，点“重新创建”
- **THEN** 游戏模式是创造，开关是关

#### Scenario: 世界列表

- **WHEN** 列表里有一个允许、一个不允许作弊的世界
- **THEN** 只有允许的那个标出 `selectWorld.commands`

### Requirement: stopsound 命令

`stopsound <玩家> [<类别>|*] [<声音>]` SHALL 照 `StopSoundCommand` 停掉正在放的声音：写了类别只停这一类，写了声音只停这个声音，都没写就全停。返回选中的玩家个数，和有没有停掉东西无关。

#### Scenario: 停一个声音

- **WHEN** 正在放 `block` 类的 `minecraft:block.anvil.land` 和 `player` 类的 `minecraft:entity.player.levelup`，执行 `stopsound @s block minecraft:block.anvil.land`
- **THEN** 前一个停了，后一个还在放；反馈是 `commands.stopsound.success.source.sound`，返回 1

#### Scenario: 不分类别

- **WHEN** 同一个声音在 `block` 和 `player` 两类里都在放，执行 `stopsound @s * minecraft:block.anvil.land`
- **THEN** 两个都停了，反馈是 `commands.stopsound.success.sourceless.sound`

#### Scenario: 全停

- **WHEN** 执行 `stopsound @s`
- **THEN** 一个声音都不剩，反馈是 `commands.stopsound.success.sourceless.any`

#### Scenario: 没有这个类别

- **WHEN** 执行 `stopsound @s nosuch`
- **THEN** 解析不过

### Requirement: 命令够得着每个在线的玩家

几个玩家在场时，每人 SHALL 是一个单独的实体：玩家名（不分大小写）、UUID 和选择器选得到每个人，条件和次序照 `EntitySelector`，看的都是那个人自己的位置、朝向、等级、模式、标签、分数、队伍、NBT、进度。`@a` 的次序 SHALL 是进来的先后。没有人在场时 SHALL 一个玩家也选不到。

#### Scenario: 按名字找别人

- **WHEN** 甲、乙在场，甲执行 `tp 乙 10 64 10`（乙的名字大小写不同也行）
- **THEN** 乙到了 (10.5, 64, 10.5)，甲没动

#### Scenario: 按远近选

- **WHEN** 甲在原点，乙在 3 格外，丙在 9 格外，甲依次选 `@a[distance=..5]`、`@a[sort=furthest,limit=1]`、`@a[sort=nearest,limit=2]`、`@p[distance=1..]`
- **THEN** 分别是甲和乙、丙、甲和乙、乙

#### Scenario: 按每人自己的样子选

- **WHEN** 甲生存、乙创造；乙 7 级、有标签 `x`、手里拿着石头、完成了一个进度，甲都没有；甲依次用 `gamemode=creative`、`level=7`、`tag=x`、`nbt={SelectedItem:{id:"minecraft:stone"}}`、`advancements={…=true}` 选 `@a`
- **THEN** 每次都只选到乙；条件取反的（`gamemode=!creative`、`tag=!x`）只选到甲

#### Scenario: 没有人在场

- **WHEN** 服务器上没有人，控制台执行 `execute if entity @a`
- **THEN** 不成立

### Requirement: 对几个玩家做的命令逐人执行

选到几个玩家时，命令 SHALL 对每个人各做一遍，只动那个人的东西。反馈照原版：一个人时写名字，几个人时写人数（`….multiple`）；返回值照原版那条命令。`title`、`tellraw`、`msg` 的话 SHALL 只有选到的人收到，反馈 SHALL 只有发命令的人收到。`tellraw`、`title` 的文字给每个人各算一遍，分数的名字写 `*` 时 SHALL 是收的那个人。

#### Scenario: 给每个人东西

- **WHEN** 甲执行 `give @a stone 3`，甲、乙在场
- **THEN** 两人各多 3 块石头，返回 2，反馈是 `commands.give.success.multiple`

#### Scenario: 只改别人的

- **WHEN** 甲执行 `gamemode creative 乙`
- **THEN** 乙是创造模式，乙的聊天栏有 `gameMode.changed`；甲还是生存模式，收到 `commands.gamemode.success.other`

#### Scenario: 经验

- **WHEN** 甲执行 `experience add @a 5 levels`、`experience query 乙 levels`
- **THEN** 两人各多 5 级，前一条返回 2，后一条返回乙的等级

#### Scenario: 私聊

- **WHEN** 甲执行 `msg 乙 你好`
- **THEN** 甲的聊天栏有 `commands.message.display.outgoing`，乙的有 `commands.message.display.incoming`，丙什么也没收到

### Requirement: 换成别的玩家执行

`execute as <玩家>` 之后，执行者 SHALL 是那个人：`@s`、不写目标的命令、用到执行者物品和进度的都是他的。命令的反馈和报错 SHALL 仍然给发命令的人（`CommandSourceStack.withEntity` 不换 `source`）；直接说给执行者的话（`sendSystemMessage`、`sendChatMessage`：`msg` 的“你对某某说”、`version`）SHALL 给换成的那个人。

#### Scenario: 每人对自己做

- **WHEN** 甲、乙在场，站在不同地方，甲执行 `execute as @a at @s run tp @s ~ ~1 ~`
- **THEN** 两人各从自己的地方升高 1 格

#### Scenario: 反馈给谁

- **WHEN** 甲执行 `execute as 乙 run clear`，乙身上有石头
- **THEN** 乙的石头没了，甲的物品没变；反馈只有甲收到

#### Scenario: 替别人私聊

- **WHEN** 甲执行 `execute as 乙 run msg 丙 你好`
- **THEN** `commands.message.display.outgoing` 是乙收到，丙收到 `commands.message.display.incoming`、写的是乙说的，甲什么也没收到

### Requirement: 标签和进度跟着玩家

玩家的标签、学会的配方、进度 SHALL 属于他自己：离开时带走，再进来还在，不落到用了同一个编号的别人身上。专用服务器 SHALL 把它们存进他的玩家存档；没有这一项的旧存档照读。

#### Scenario: 离开再进来

- **WHEN** 乙有标签 `x`、完成了一个进度，离开；丁进来，用了乙的编号；乙再进来
- **THEN** 丁没有 `x`、没有那个进度，乙都有

#### Scenario: 存盘

- **WHEN** 专用服务器上乙有标签 `x`，存盘、停服、重开，乙进来
- **THEN** 乙有标签 `x`

### Requirement: data modify 的 compute 来源

照 `DataCommands`、`LootContextSources`。`data modify <目标> <路径> <操作> compute` 后面 SHALL 能接 `default`、`block <位置>`、`entity <目标>`，再接 `float <提供器>` 或 `integer <提供器>`，算出来的一个数作来源，分别写成 `float`、`int`。算不出来或者不是有限数时 SHALL 用 0，不报错。

#### Scenario: 写进存储

- **WHEN** 依次执行 `data modify storage x:y a set compute default integer +7`、`data modify storage x:y b set compute default float +1.5`（不带正号会读成名字）
- **THEN** 存储是 `{a:7,b:1.5f}`

#### Scenario: 算不出来

- **WHEN** 整数提供器除以 0，用 `compute default integer` 写进 `c`
- **THEN** `c` 是 0，命令成功

#### Scenario: 没加载的位置

- **WHEN** 用 `compute block` 指一个没加载的位置
- **THEN** 报 `argument.pos.unloaded`，存储不变
