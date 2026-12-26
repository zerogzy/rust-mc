## Why

`item`、`loot`、`enchant`、`recipe` 四条命令没有。物品除了耐久和名字存不下别的组件，`give @s stone[lore=[…]]` 给的是普通石头；物品条件只认 `count`；`execute if predicate`、`if slots` 不能执行，`if items` 只看玩家身上。试点数据包 Factory Mechanics 还缺东西的 23 个函数里，14 个缺的是 `loot` 或 `item`。

## What Changes

- 物品能带原版的任何组件：命令、NBT、战利品表都能写，读得回来，随存档，能不能叠在一起照组件算。`max_stack_size`、`max_damage`、`damage`、`unbreakable`、`custom_name`、`item_name`、`lore` 在游戏里起作用。
- 物品条件写全：组件有没有、组件等于、`~` 谓词、取反、或。
- 命令读数据包和官方 jar 里的战利品表、谓词、物品修饰器、槽来源，也认写在命令里的。
- 新命令 `item`、`loot`、`enchant`、`recipe`。
- `execute if predicate`、`execute if slots`、`execute if items block`；槽名写全（末影箱、生物的装备、掉落物和物品展示的那一格）。
- 方块 NBT 的 `LootTable`：打开箱子时照表装东西。
- `particle` 的物品、方块、颜色这些参数。

## Capabilities

### New Capabilities

- `commands-items`：物品组件、物品条件、槽、数据包的战利品表和谓词、`item`、`loot`、`enchant`、`recipe`。

### Modified Capabilities

- `commands-core`：「execute 条件」「改玩家的命令」「输出的命令」「引擎没有的内容」跟着改。
- `commands-entities`：「方块的 NBT」加 `LootTable`。

## Impact

- `crates/sim/src/item.rs`：`Stack` 多一个字段 `comps`（组件的编号）；`max`、`durability`、`same` 看组件。
- `crates/sim/src/commands/`：新目录 `loot/`，新文件 `components.rs`、`item_test.rs`、`slots.rs`、`cmd/{item,loot,enchant,recipe}.rs`；`args.rs`、`item_nbt.rs`、`block_nbt.rs`、`function.rs`、`cmd/{execute,player,output}.rs` 跟着改。
- `crates/client`：存档的物品多 `components`；物品提示显示说明文字；打开世界时把官方 jar 交给命令引擎。`crates/jvmbridge`：过桥的一格物品多一个数。
- 存档：物品多 `components`，玩家的命令数据多已学会的配方；旧存档读得了。
- 挖方块、打死生物的掉落不变，仍走 `rules.rs` 和 `loot.rs`。
- 不做：附魔、药水的效果（内容取舍去掉了）；`item_model`、`custom_model_data` 等组件的画面；配方书按学没学会过滤（记 `debt.md`）。
