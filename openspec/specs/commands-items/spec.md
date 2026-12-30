# commands-items Specification

## Purpose

命令和数据包怎么读写物品：物品的组件、物品条件、各种实体和容器的槽，数据包和官方 jar 里的战利品表、谓词、物品修饰器，以及 `item`、`loot`、`enchant`、`recipe` 四条命令。

## Requirements

### Requirement: 物品组件

物品 SHALL 能带原版 26.3 注册表里的任何组件，写法照 `ItemParser`：`物品[组件=值,!组件]`。不认识的组件报 `arguments.item.component.unknown`，写了两次报 `arguments.item.component.repeated`，值不对报 `arguments.item.component.malformed`（查哪些组件的值见 design.md D3）。组件 SHALL 随物品走：放进箱子、掉在地上、存档再读都在，`data get` 读得到。组件不一样的物品 SHALL 不能叠在一起。`max_stack_size`、`max_damage`、`damage`、`unbreakable`、`custom_name`、`item_name`、`lore` SHALL 在游戏里起作用。

#### Scenario: 给带组件的物品

- **WHEN** 执行 `give @s stone[custom_name="x",lore=["a","b"],custom_data={k:1}] 2`，再执行 `data get entity @s SelectedItem.components`
- **THEN** 手里是 2 个石头，名字是 `x`；读出来有 `minecraft:custom_name`、`minecraft:lore`、`minecraft:custom_data` 三项，值和写的一样

#### Scenario: 不同组件不叠

- **WHEN** 空物品栏，依次执行 `give @s stone[custom_data={k:1}]`、`give @s stone[custom_data={k:2}]`、`give @s stone[custom_data={k:1}]`
- **THEN** 占两格：2 个和 1 个

#### Scenario: 最大堆叠数

- **WHEN** 执行 `give @s stone[max_stack_size=16] 20`
- **THEN** 占两格：16 个和 4 个

#### Scenario: 不可破坏

- **WHEN** 拿着 `iron_pickaxe[unbreakable={}]` 用掉耐久
- **THEN** 耐久不变

#### Scenario: 写错

- **WHEN** 依次解析 `give @s stone[nosuch=1]`、`give @s stone[lore=["a"],lore=["b"]]`、`give @s stone[max_stack_size=0]`
- **THEN** 依次报 `arguments.item.component.unknown`、`arguments.item.component.repeated`、`arguments.item.component.malformed`

#### Scenario: 随存档

- **WHEN** 物品栏里有 `stone[lore=["a"]]`，保存世界再打开
- **THEN** 还带着同样的 `lore`

### Requirement: 物品条件

`clear`、`execute if items`、槽来源的物品条件 SHALL 照 `ItemPredicateArgument`：`<物品>`、`#标签`、`*` 后面跟 `[…]`，里面用 `,` 表示都要、`|` 表示有一个就行、`!` 取反，每一项是 `组件`（有这个组件）、`组件=值`（相等）或 `谓词~值`。`count` 两种写法都认。比的是连默认组件一起算的组件。不认识的组件报 `arguments.item.component.unknown`，不认识的谓词报 `arguments.item.predicate.unknown`，值不对报 `arguments.item.predicate.malformed`。

#### Scenario: 组件相等

- **WHEN** 手里是 `stone[custom_data={a:1,b:2}]`，依次执行 `execute if items entity @s weapon *[custom_data={a:1}]`、`…*[custom_data~{a:1}]`、`…*[custom_data={a:1,b:2}]`
- **THEN** 不通过、通过、通过

#### Scenario: 默认组件

- **WHEN** 手里是没带组件的 `iron_pickaxe`，依次执行 `execute if items entity @s weapon *[max_damage]`、`…*[max_stack_size=1]`、`…*[food]`
- **THEN** 通过、通过、不通过

#### Scenario: 或和取反

- **WHEN** 手里是 3 个石头，依次执行 `execute if items entity @s weapon *[count=3|count=5]`、`…*[!count=3]`、`…*[count~{min:2},!damage]`
- **THEN** 通过、不通过、通过

#### Scenario: 清掉带组件的

- **WHEN** 有一个 `stone[custom_data={k:1}]` 和 5 个普通石头，执行 `clear @s stone[custom_data~{k:1}]`
- **THEN** 返回 1，普通石头还在

#### Scenario: 不认识的谓词

- **WHEN** 解析 `clear @s *[nosuch~{}]`
- **THEN** 报 `arguments.item.predicate.unknown`

### Requirement: 槽

命令里的槽 SHALL 照 `SlotSourceArgument`：先认 `SlotRanges` 的名字（`container.*`、`hotbar.*`、`inventory.*`、`enderchest.*`、`weapon.*`、`armor.*`、`contents`、`mob.inventory.*`、`horse.*`、`saddle`、`player.cursor`、`player.crafting.*`），不是名字时当槽来源：数据包 `slot_source/` 里的 id，或者写在命令里的 NBT，种类有 `group`、`filtered`、`limit_slots`、`slot_range`、`contents`、`empty`。不认识的名字报错。实体没有的槽 SHALL 跳过。生物身上的装备 SHALL 和 `data` 命令读写的 `equipment` 是同一份。

#### Scenario: 末影箱

- **WHEN** 执行 `item replace entity @s enderchest.3 with stone 2`
- **THEN** 末影箱第 4 格是 2 个石头

#### Scenario: 生物的装备

- **WHEN** 对一头猪执行 `item replace entity @e[type=pig,limit=1] armor.head with stone`，再读它的 `equipment.head.id`
- **THEN** 读到 `"minecraft:stone"`

#### Scenario: 槽来源

- **WHEN** 快捷栏第 1、2、3 格是石头、泥土、石头，执行 `execute if slots entity @s {type:"limit_slots",limit:1,slot_source:{type:"filtered",item_filter:{items:"stone"},slot_source:{type:"slot_range",slots:"hotbar.*"}}}`
- **THEN** 返回 1

### Requirement: 战利品表、谓词、修饰器从哪里读

命令用到的战利品表、谓词（`predicate/`）、物品修饰器（`item_modifier/`）、槽来源（`slot_source/`）SHALL 从官方 jar、模组 jar、世界的数据包读，后面的盖前面的；也 SHALL 能把内容直接写在命令里。没有这个 id 报 `argument.resource_or_id.no_such_element`，写在命令里的内容不对报 `argument.resource_or_id.failed_to_parse`。数据包里写错的文件 SHALL 写警告并跳过，不影响别的文件。找不到官方 jar 时 SHALL 照样能玩，原版的表当作没有。

#### Scenario: 数据包的表

- **WHEN** 数据包有表 `t:a`（一定掉 3 个石头），执行 `loot give @s loot t:a`
- **THEN** 得到 3 个石头，返回 1

#### Scenario: 写在命令里

- **WHEN** 执行 `loot give @s loot {pools:[{rolls:1,entries:[{type:"item",name:"dirt"}]}]}`
- **THEN** 得到 1 个泥土

#### Scenario: 没有这张表

- **WHEN** 解析 `loot give @s loot t:nosuch`、`loot give @s loot {pools:3}`
- **THEN** 依次报 `argument.resource_or_id.no_such_element`、`argument.resource_or_id.failed_to_parse`

#### Scenario: 官方 jar 的表

- **WHEN** 装着官方 jar，执行 `loot spawn ~ ~ ~ loot minecraft:chests/simple_dungeon`
- **THEN** 地上多了东西；官方 jar 里每一张战利品表、每一个谓词都读得进来

#### Scenario: 一个文件写错

- **WHEN** 数据包里 `t:bad` 不是合格的表，`t:a` 是好的
- **THEN** 日志有一条警告，`t:a` 照样能用，`t:bad` 当作没有

### Requirement: 战利品表怎么掷

SHALL 照原版 26.3 `world/level/storage/loot` 掷：池、权重、条目、函数、条件、数的种类都照原版注册表。表写了 `random_sequence` 时 SHALL 用世界种子的那条随机序列，同一个种子掷出来和原版一样。引擎没有的物品 SHALL 照样占权重，掉落里没有它。表绕回自己时 SHALL 写警告、不卡死。

#### Scenario: 和原版一样

- **WHEN** 用同一个世界种子、同一个上下文，把导出对照数据的那几张表各掷 20 次
- **THEN** 每次的物品、个数和原版导出的一样（去掉引擎没有的物品）

#### Scenario: 函数写组件

- **WHEN** 掷一张表，条目是 `stone`，修饰是 `set_components`（`lore`）、`set_name`、`set_custom_data`
- **THEN** 掉的石头带这三样组件

#### Scenario: 条件看实体和工具

- **WHEN** 表的条件是 `entity_properties`（`this` 是玩家）和 `match_tool`（带精准采集附魔），执行 `loot give @s mine 0 70 0 iron_axe[enchantments={silk_touch:1}]`，再用不带附魔的斧头执行
- **THEN** 前一次掉，后一次不掉

#### Scenario: 绕回自己

- **WHEN** 表 `t:loop` 的条目是 `t:loop`，掷它
- **THEN** 什么都不掉，日志有警告

### Requirement: item 命令

SHALL 有 `item replace|fill|override entity <目标> <槽>`、`block <坐标> <槽>`，后面跟 `with <物品> [个数]` 或 `from entity|block <来源> <槽> [修饰器]`，和 `item modify entity|block … <槽> <修饰器>`，权限和反馈照 `ItemCommands`。`replace` 依次放，来源用完就停；`fill` 来源循环用；`override` 来源用完的格子放空。方块不是容器报 `commands.item.target.not_a_container` 或 `commands.item.source.not_a_container`，没有这样的槽报 `commands.item.target.no_such_slot` 或 `commands.item.source.no_such_slot`，什么都没变报 `commands.item.target.failed`。

#### Scenario: 放进槽

- **WHEN** 执行 `item replace entity @s hotbar.0 with stone 3`
- **THEN** 快捷栏第 1 格是 3 个石头，返回 1，反馈 `commands.item.entity.replace.success.single.known_item`

#### Scenario: 从箱子复制

- **WHEN** 箱子第 1、2 格是石头和泥土，执行 `item replace entity @s hotbar.* from block 2 70 2 container.*`，换成 `fill`、`override` 各执行一次
- **THEN** 三次分别照依次放、循环放、用完放空的规则；箱子里的不变

#### Scenario: 改物品

- **WHEN** 手里是 5 个石头，执行 `item modify entity @s weapon {type:"set_count",count:2}`
- **THEN** 手里是 2 个石头

#### Scenario: 不是容器

- **WHEN** 对一格石头执行 `item replace block 2 70 2 container.0 with stone`
- **THEN** 报 `commands.item.target.not_a_container`

#### Scenario: 没有这个槽

- **WHEN** 对一个 `marker` 执行 `item replace entity @e[type=marker] armor.head with stone`
- **THEN** 报 `commands.item.target.no_such_slot`

### Requirement: loot 命令

SHALL 有 `loot give <玩家>`、`insert <坐标>`、`spawn <位置>`、`replace entity <目标> <槽> [个数]`、`replace block <坐标> <槽> [个数]`，来源 `loot <表>`、`fish <表> <坐标> [工具|mainhand|offhand]`、`kill <实体>`、`mine <坐标> [工具|mainhand|offhand]`，权限和反馈照 `LootCommand`。没有战利品表的方块报 `commands.drop.no_loot_table.block`，没有的实体报 `commands.drop.no_loot_table.entity`，执行者手里不能拿东西报 `commands.drop.no_held_items`。`kill` 不伤害那个实体，`mine` 不破坏方块。

#### Scenario: 掉在地上

- **WHEN** 执行 `loot spawn 0 70 0 loot t:a`（`t:a` 掉 3 个石头）
- **THEN** (0, 70, 0) 多一个 3 个石头的掉落物，反馈 `commands.drop.success.single`

#### Scenario: 挖

- **WHEN** (0, 70, 0) 是石头，执行 `loot give @s mine 0 70 0 iron_pickaxe`
- **THEN** 得到圆石，石头还在，反馈 `commands.drop.success.single_with_table`

#### Scenario: 塞进箱子

- **WHEN** 箱子第 1 格有 63 个石头，执行 `loot insert 2 70 2 loot t:a`
- **THEN** 第 1 格 64 个，第 2 格 2 个

#### Scenario: 换掉几格

- **WHEN** 执行 `loot replace entity @s hotbar.0 3 loot t:a`
- **THEN** 快捷栏第 1 格是 3 个石头，第 2、3 格空了

#### Scenario: 没有表

- **WHEN** 执行 `loot give @s kill @e[type=marker,limit=1]`
- **THEN** 报 `commands.drop.no_loot_table.entity`

### Requirement: enchant 命令

`enchant <目标> <附魔> [等级]` SHALL 有原版的语法树和权限。能用的是登记了的附魔（能力 `enchantments`）：没装打开原版附魔的模组时注册表里没有原版的，任何原版附魔名 SHALL 报 `argument.resource.not_found`。登记了的 SHALL 照 `EnchantCommand` 判断等级、手里有没有东西、合不合适，补全 SHALL 列出它们。反馈里写的物品 SHALL 是稀有度的颜色，附了魔的照 `ItemStack.getRarity`：普通、少见变稀有，稀有变史诗（`ItemStack.getDisplayName`）。

#### Scenario: 没有这个附魔

- **WHEN** 没装 `vanilla_extra`，执行 `enchant @s sharpness 2`
- **THEN** 报 `argument.resource.not_found`，手里的东西不变

#### Scenario: 语法

- **WHEN** 解析 `enchant @s`
- **THEN** 报命令不完整

#### Scenario: 附上原版的附魔

- **WHEN** 装着 `vanilla_extra`，手拿铁剑执行 `enchant @s sharpness 2`
- **THEN** 返回 1，铁剑的 `minecraft:enchantments` 是 `{"minecraft:sharpness":2}`

#### Scenario: 附不上

- **WHEN** 装着 `vanilla_extra`，手拿锋利 2 的铁剑，依次执行 `enchant @s sharpness 6`、`enchant @s smite 1`、`enchant @s efficiency 1`
- **THEN** 依次报 `commands.enchant.failed.level`（6、5）、`commands.enchant.failed.incompatible`、`commands.enchant.failed.incompatible`，铁剑不变

#### Scenario: 补全

- **WHEN** 登记了锋利、亡灵杀手、效率三种，补全 `enchant @s ` 和 `enchant @s minecraft:sh`
- **THEN** 前一个列出这三种的完整 id，后一个只有 `minecraft:sharpness`

#### Scenario: 反馈的颜色

- **WHEN** 依次执行 `give @s iron_sword`、`give @s iron_sword[enchantments={sharpness:5}]`
- **THEN** 反馈里的铁剑依次是 0xFFFFFF、0x55FFFF

### Requirement: recipe 命令

`recipe give|take <玩家> <配方>|*` SHALL 照 `RecipeCommand` 改玩家学会的配方，返回变了几个。原版、模组 jar、数据包的配方都认；没有的报 `recipe.notFound`，特殊配方（`crafting_special_*`）不算。什么都没变报 `commands.recipe.give.failed`、`commands.recipe.take.failed`。学会的配方 SHALL 随存档。规则 `limited_crafting` 是 `true` 时 SHALL 只能合成学会的原版配方。

#### Scenario: 学会和忘掉

- **WHEN** 新玩家依次执行 `recipe give @s stick`、`recipe give @s stick`、`recipe take @s stick`
- **THEN** 返回 1；报 `commands.recipe.give.failed`；返回 1

#### Scenario: 全部

- **WHEN** 新玩家执行 `recipe give @s *`
- **THEN** 返回的个数和从原版导出的一样

#### Scenario: 没有这个配方

- **WHEN** 执行 `recipe give @s nosuch`
- **THEN** 报 `recipe.notFound`

#### Scenario: 只能合成学会的

- **WHEN** `limited_crafting` 是 `true`，没学会 `stick`，在合成格里摆两块木板；学会以后再看
- **THEN** 先没有成品，后有 4 根木棍
