# commands-entities Specification

## Purpose

命令看到的实体：掉在地上的物品、展示实体和 `marker`、`interaction`，实体的 UUID，实体和方块的 NBT，`execute on`，原版自带的实体类型标签，展示实体的画面。

## Requirements

### Requirement: 实体的 UUID

每个命令看得到的实体 SHALL 有 UUID。玩家的照原版离线模式从名字算（`UUID.nameUUIDFromBytes("OfflinePlayer:" + 名字)`）；别的实体第一次用到时随机给一个版本 4 的，之后不变，随存档。实体参数和记分板的名字里写 UUID SHALL 选到这个实体；非玩家实体在记分板里的名字 SHALL 是它的 UUID（小写、带连字符）。

#### Scenario: 玩家的 UUID

- **WHEN** 名叫 `Player` 的玩家执行 `data get entity @s UUID`
- **THEN** 反馈里是 `[I; -1608632253, -450807400, -1786055591, -2146546415]`

#### Scenario: 用 UUID 选实体

- **WHEN** 召唤一头猪，取它的 UUID 写成字符串 `u`，执行 `tag u add x`
- **THEN** 返回 1，`@e[tag=x]` 选到这头猪；UUID 的版本位是 4；写一个没有实体用的 UUID 报 `argument.entity.notfound.entity`

#### Scenario: 分数记在 UUID 上

- **WHEN** 对一头猪执行 `scoreboard players set @e[type=pig,limit=1] obj 7`，把命令数据和生物存了再读
- **THEN** `scoreboard players list` 列出的名字是这头猪的 UUID；读回来以后这头猪的 UUID 和分数都没变

### Requirement: 掉落物和命令实体

掉在地上的物品（`minecraft:item`）和命令实体（`minecraft:marker`、`item_display`、`block_display`、`text_display`、`interaction`）SHALL 能用 `summon` 召唤，能被选择器选中（`type=`、`tag=`、`distance=` 等条件照常），能 `tp`、`kill`、`tag`、记分。命令实体不动、不受重力、不和别的东西碰撞，随命令数据存档。`kill` 掉落物和命令实体 SHALL 当场去掉。`summon item` 没给 `Item` 时照原版：命令成功，实体随即消失。

#### Scenario: 召唤和选中掉落物

- **WHEN** 执行 `summon item ~ ~1 ~ {Item:{id:"minecraft:stone",count:3},Tags:["d"]}`
- **THEN** 世界里多一个 3 个石头的掉落物；`execute if entity @e[type=item,tag=d]` 返回 1；`kill @e[type=item]` 返回 1，掉落物没了

#### Scenario: 标记实体

- **WHEN** 执行 `summon marker 3 70 3 {Tags:["m"]}`、`tp @e[type=marker] 5 71 5`、`execute at @e[tag=m] run setblock ~ ~ ~ stone`
- **THEN** (5, 71, 5) 是石头；`@e[type=!marker]` 选不到它；`kill @e[tag=m]` 以后选不到

#### Scenario: 命令实体随存档

- **WHEN** 召唤一个带标签的 `marker` 和一个 `block_display`，存了再读
- **THEN** 两个都在，位置、标签、UUID 和 NBT 不变

#### Scenario: 没给物品的掉落物

- **WHEN** 执行 `summon item ~ ~ ~`
- **THEN** 命令返回 1，`@e[type=item]` 选不到东西

### Requirement: 实体的 NBT

`data get|merge|modify|remove entity`、`execute if|unless data entity`、`execute store … entity` SHALL 照 `EntityDataAccessor` 读写实体的 NBT，键名和类型照原版 26.3 的 `saveWithoutId`（见 `commands-entity-data` 的 design.md D3）；方块状态照 `BlockState.CODEC` 写成名字，或者 `{id, properties}`。引擎没有对应东西的键 SHALL 原样记住、读得回来。写的时候类型不对的值照原版忽略；UUID 改不了。对玩家写 SHALL 报 `commands.data.entity.invalid`。`summon` 带的 NBT SHALL 照同样的规则载入。选择器的 `nbt=` SHALL 照 `NbtUtils.compareNbt` 和实体的 NBT 比，可以取反。

#### Scenario: 读

- **WHEN** 玩家站在 (0.5, 64, 0.5)，执行 `data get entity @s Pos`、`data get entity @s Pos[1]`
- **THEN** 前一条的反馈里是 `[0.5d, 64.0d, 0.5d]`；后一条返回 64

#### Scenario: 写生物

- **WHEN** 召唤一头猪，执行 `data merge entity @e[type=pig,limit=1] {Health:3f}`、`data modify entity @e[type=pig,limit=1] Pos[1] set value 80d`
- **THEN** 猪的血是 3，高度是 80；再执行一次同样的 `merge` 报 `commands.data.merge.failed`

#### Scenario: 玩家改不了

- **WHEN** 执行 `data merge entity @s {Health:1f}`
- **THEN** 报 `commands.data.entity.invalid`，玩家的血不变

#### Scenario: 召唤时带 NBT

- **WHEN** 执行 `summon pig ~ ~ ~ {Health:2f,Rotation:[90f,10f],NoAI:1b,CustomName:"Bob"}`
- **THEN** 猪的血是 2、朝向 90、俯仰 10；`data get entity` 读得到 `NoAI` 是 `1b`；反馈里的名字是 `Bob`，`@e[name=Bob]` 选到它

#### Scenario: 多出来的键

- **WHEN** 对一个 `marker` 执行 `data merge entity @e[type=marker,limit=1] {data:{a:{b:5}}}`，再执行 `data get entity @e[type=marker,limit=1] data.a.b`
- **THEN** 返回 5

#### Scenario: nbt 条件

- **WHEN** 有两头猪，一头 `Health` 是 2，执行 `kill @e[type=pig,nbt={Health:2f}]`、再执行 `execute if entity @e[type=pig,nbt=!{Health:2f}]`
- **THEN** 前一条返回 1，后一条返回 1

#### Scenario: 存进实体

- **WHEN** 假人 `#n` 在 `obj` 上是 6，执行 `execute store result entity @e[type=pig,limit=1] Health float 0.5 run scoreboard players get #n obj`
- **THEN** 猪的血是 3

#### Scenario: 展示实体的键

- **WHEN** 执行 `summon block_display ~ ~ ~ {block_state:"stone",transformation:{translation:[0f,1f,0f],left_rotation:[0f,0f,0f,1f],scale:[2f,2f,2f],right_rotation:[0f,0f,0f,1f]}}`，再读 `transformation.scale[0]`、`block_state`、`billboard`
- **THEN** 依次是 2、`"minecraft:stone"`、`"fixed"`

#### Scenario: 方块状态的写法

- **WHEN** 召唤 `block_display`，`block_state` 分别写 `{id:"oak_log",properties:{axis:"x"}}`、旧版本的 `{Name:"minecraft:stone"}`，再读 `block_state`
- **THEN** 第一个是横着的橡木原木，读出来带 `id` 和 `properties.axis` 是 `"x"`；第二个照 26.3 不认，读出来是 `"minecraft:air"`

### Requirement: 方块的 NBT

`data get|merge|modify|remove block`、`execute if|unless data block`、`execute store … block` SHALL 照 `BlockDataAccessor` 读写方块实体的 NBT（认得的键见 `commands-entity-data` 的 design.md D5），读出来带 `id`、`x`、`y`、`z`。那一格没有方块实体 SHALL 报 `commands.data.block.invalid`。`setblock`、`fill` 带的 NBT SHALL 载入放下的方块，换掉的方块不带 `destroy` 不掉里面的东西；`execute if block`、`fill … replace` 的方块条件里写的 NBT SHALL 照 `NbtUtils.compareNbt` 比。原版能带战利品表的容器 SHALL 认 `LootTable`、`LootTableSeed`：玩家打开、漏斗吸、被破坏、`item` 和 `loot` 碰到时照表装好，键去掉；`data get` 不装。

#### Scenario: 放下带东西的箱子

- **WHEN** 执行 `setblock 2 70 2 chest{Items:[{Slot:3b,id:"minecraft:stone",count:2}]}`，再执行 `data get block 2 70 2 Items[0].count`、`data get block 2 70 2 x`
- **THEN** 箱子第 3 格是 2 个石头；两条分别返回 2、2

#### Scenario: 改方块

- **WHEN** 对上面的箱子执行 `data modify block 2 70 2 Items[0].count set value 5`、`data remove block 2 70 2 Items[0]`
- **THEN** 第一条以后第 3 格是 5 个石头；第二条以后箱子是空的

#### Scenario: 不是方块实体

- **WHEN** 对一格石头执行 `data get block …`
- **THEN** 报 `commands.data.block.invalid`

#### Scenario: 方块条件里的 NBT

- **WHEN** 箱子里有石头，执行 `execute if block 2 70 2 chest{Items:[{id:"minecraft:stone"}]}`、`execute if block 2 70 2 chest{Items:[{id:"minecraft:dirt"}]}`
- **THEN** 前一条返回 1，后一条失败

#### Scenario: 告示牌

- **WHEN** 执行 `setblock 2 70 2 oak_sign{front_text:{messages:["a","b","",""]}}`，再读 `front_text.messages[1]`
- **THEN** 告示牌正面第二行是 `b`；读出来是 `"b"`

#### Scenario: 箱子的战利品表

- **WHEN** 执行 `setblock 2 70 2 chest{LootTable:"t:a",LootTableSeed:5L}`（`t:a` 掉 3 个石头），先 `data get block 2 70 2 LootTable`，再由玩家打开
- **THEN** 先读到 `"t:a"`，箱子还是空的；打开后里面一共有 3 个石头，`LootTable` 没有了

#### Scenario: 换掉带东西的方块

- **WHEN** 箱子里有 3 个石头，执行 `setblock 2 70 2 dirt`；另一次执行 `setblock 2 70 2 dirt destroy`
- **THEN** 第一次什么都不掉；第二次掉出 3 个石头

### Requirement: execute on

`execute on <关系>` SHALL 照 `ExecuteCommand.createRelationOperations` 把执行者换成有这个关系的实体：`vehicle`、`passengers`、`controller`、`owner`、`leasher`、`target`、`attacker`、`origin`；位置、朝向不变。没有这个关系的实体 SHALL 让这一支不执行。

#### Scenario: 主人

- **WHEN** 有一只驯服了的狼，执行 `execute as @e[type=wolf] on owner run tag @s add o`
- **THEN** 玩家有标签 `o`

#### Scenario: 骑着

- **WHEN** 玩家骑着一头猪，执行 `execute on vehicle run tag @s add v`、`execute as @e[type=pig] on passengers run tag @s add p`、`execute as @e[type=pig] on controller run tag @s add c`
- **THEN** 猪有标签 `v`，玩家有标签 `p` 和 `c`

#### Scenario: 没有这个关系

- **WHEN** 玩家没骑东西，执行 `execute on vehicle run say x`；对一头猪执行 `execute as @e[type=pig] on origin run say x`
- **THEN** 都不执行，聊天栏没有多出话

### Requirement: 原版的实体类型标签

原版 26.3 自带的实体类型标签 SHALL 能在 `type=#minecraft:…` 里用，成员是其中引擎有的种类；一个成员都没有的标签选不到东西，不报错。数据包里同名的标签照原版和它合并，`replace` 为真时替换。

#### Scenario: 用原版的标签

- **WHEN** 有一头猪和一只羊，原版的 `#minecraft:followable_friendly_mobs` 里有猪和羊，执行 `execute if entity @e[type=#minecraft:followable_friendly_mobs]`
- **THEN** 返回 2

#### Scenario: 没有成员的标签

- **WHEN** 执行 `execute if entity @e[type=#minecraft:skeletons]`
- **THEN** 解析得过，执行失败（一个都没选到），不列为缺

### Requirement: 展示实体的画面

客户端 SHALL 把 `block_display`、`item_display`、`text_display` 画在它们的位置上，乘上 `transformation` 和实体的朝向；`billboard` 是 `center` 时朝着镜头。`interaction` 不画；玩家的准星对着它的盒子（`width`、`height`）按右键、左键时 SHALL 分别记进它的 `interaction`、`attack`（玩家的 UUID 和世界时间）。命令实体随世界存档。

#### Scenario: 要画的东西

- **WHEN** 世界里有一个 `block_display`（石头，放大 2 倍）和一个 `text_display`（文字 `hi`）
- **THEN** 这一帧要画的展示实体有两个：一个是石头的模型、矩阵带着 2 倍缩放和实体的位置，一个是文字 `hi`

#### Scenario: 点 interaction

- **WHEN** 玩家面前 2 格有一个 `interaction`（宽 1、高 1），对着它按右键
- **THEN** `data get entity @e[type=interaction,limit=1] interaction.player` 是玩家的 UUID；没对着它时按右键不记

#### Scenario: 存档

- **WHEN** 在游戏里召唤一个 `marker`，存档再打开
- **THEN** `@e[type=marker]` 还选得到它
