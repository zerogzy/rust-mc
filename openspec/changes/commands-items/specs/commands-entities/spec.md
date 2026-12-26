## MODIFIED Requirements

### Requirement: 方块的 NBT

`data get|merge|modify|remove block`、`execute if|unless data block`、`execute store … block` SHALL 照 `BlockDataAccessor` 读写方块实体的 NBT（认得的键见 `commands-entity-data` 的 design.md D5），读出来带 `id`、`x`、`y`、`z`。那一格没有方块实体 SHALL 报 `commands.data.block.invalid`。`setblock`、`fill` 带的 NBT SHALL 载入放下的方块；换掉的方块里的东西没有了，只有 `destroy` 才掉出来；`execute if block`、`fill … replace` 的方块条件里写的 NBT SHALL 照 `NbtUtils.compareNbt` 比。原版能带战利品表的容器 SHALL 认 `LootTable`、`LootTableSeed`：玩家打开、漏斗吸、被破坏、`item` 和 `loot` 命令碰到时照表装好东西，这两个键去掉；`data get` 不装。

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
