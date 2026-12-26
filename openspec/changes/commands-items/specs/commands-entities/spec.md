## MODIFIED Requirements

### Requirement: 方块的 NBT

`data get|merge|modify|remove block`、`execute if|unless data block`、`execute store … block` SHALL 照 `BlockDataAccessor` 读写方块实体的 NBT（认得的键见 `commands-entity-data` 的 design.md D5），读出来带 `id`、`x`、`y`、`z`。那一格没有方块实体 SHALL 报 `commands.data.block.invalid`。`setblock`、`fill` 带的 NBT SHALL 载入放下的方块；`execute if block`、`fill … replace` 的方块条件里写的 NBT SHALL 照 `NbtUtils.compareNbt` 比。原版能带战利品表的容器 SHALL 认 `LootTable`、`LootTableSeed`：玩家打开、漏斗吸、被破坏、`item` 和 `loot` 命令碰到时照表装好东西，这两个键去掉；`data get` 不装。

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
