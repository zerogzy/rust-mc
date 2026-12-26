## MODIFIED Requirements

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

- **WHEN** 解析 `summon zombie ~ ~ ~`、`give @s enchanted_book`、`advancement grant @s everything`
- **THEN** 都解析得过，每条都列出缺的东西

#### Scenario: 执行时

- **WHEN** 执行 `give @s stone[custom_name="x"] 2` 和 `advancement grant @s everything`
- **THEN** 前一条给了 2 个叫 `x` 的石头；后一条失败，说明里有缺的东西

#### Scenario: 原版也没有

- **WHEN** 解析 `summon minecraft:nosuch`
- **THEN** 报 `argument.resource.not_found`
