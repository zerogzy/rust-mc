## Why

`vanilla-commands` 留下的缺口里，数据包最常撞上的是实体这一块：选不到掉在地上的物品，没有展示实体和 `marker`，`data … entity|block` 和 `nbt=` 一执行就报错，生物没有 UUID。Factory Mechanics 的 108 个有缺的函数里大半缺的是这些。续期要把原版命令做全，这是后面物品、进度几步的地基。

## What Changes

- 命令看得到的实体多三类：掉在地上的物品（`minecraft:item`）、命令实体（`marker`、`item_display`、`block_display`、`text_display`、`interaction`）。都能召唤、选中、传送、杀死、加标签、记分。
- 每个实体有 UUID：玩家的照原版离线模式从名字算，别的随机。能用 UUID 选实体，记分板里非玩家实体的名字就是 UUID，随存档不变。
- 实体的 NBT：`data get|merge|modify|remove entity`、`execute if data entity`、`execute store … entity`、选择器的 `nbt=`、`summon` 带的 NBT。键名照原版 26.3；引擎没有对应东西的键原样记住、读得回来。玩家的 NBT 只能读。
- 方块的 NBT：`data … block`、`execute if data block`、`execute store … block`，`setblock`、`fill` 带的 NBT，`execute if block` 和 `fill … replace` 的方块条件里的 NBT。
- `execute on`（`vehicle`、`passengers`、`controller`、`owner`、`leasher`、`target`、`attacker`、`origin`）。
- 原版自带的实体类型标签从官方 jar 导出，`type=#minecraft:…` 能用。
- 客户端：展示实体画出来（位置、变换、文字），`interaction` 记下玩家的左键、右键。
- **BREAKING（存档）**：`world.json` 里 `commands` 一项的写法变了（生物的分数改按 UUID 记，多了 UUID 和命令实体），旧存档里生物的分数和标签读不回来，别的照常。

## Capabilities

### New Capabilities

- `commands-entities`：命令看到的实体、UUID、实体和方块的 NBT、`execute on`、实体类型标签、展示实体的画面。

### Modified Capabilities

- `commands-core`：「引擎没有的内容」「实体标签」跟着改（缺的东西少了）。
- `commands-functions`：「缺口清单」的例子换成仍然缺的东西。

## Impact

- `crates/sim/src/commands/`：新文件 `entities.rs`（命令实体和 UUID）、`entity_nbt.rs`、`block_nbt.rs`、`item_nbt.rs`、`cmd/on.rs`；`entity.rs`、`selector.rs`、`cmd/data.rs`、`cmd/world.rs`、`cmd/execute.rs`、`mod.rs` 跟着改。`Host` 多几个带默认实现的方法（掉落物、骑乘）。
- `crates/sim/data/`：多一份原版实体类型标签；`tools/命令导出/` 多一个导出脚本。
- `crates/modtest/src/commandhost.rs`、`crates/client/src/vanilla_commands.rs`：实现新的宿主方法。
- `crates/client`：新文件画展示实体、处理 `interaction` 的点击；测试数据包和视图 `commands:show` 加上展示实体。
- 不做：盔甲架、物品展示框、TNT、下落的方块、矿车和船等引擎里另有一套的实体仍然选不到（记 `debt.md`）；物品的数据组件留给下一个变更 `commands-items`，这一步物品 NBT 里的 `components` 记住但不起作用。
