## Context

`item::Stack` 是 `Copy` 的，只有编号、个数、耐久、`tag`、名字的编号（`title`）。`sim/src/loot.rs` 是给模组 jar 的战利品表引擎，只有方块、工具、爆炸这几样上下文，掷出来的只有物品和个数，不支持的写法整张表不掉东西（`mod-resources`、`mod-recipes-loot` 的规格）。命令引擎的 `function::Library` 已经会读世界的数据包和模组 jar。原版对应：`ItemCommands`、`LootCommand`、`EnchantCommand`、`RecipeCommand`、`ItemParser`、`ItemPredicateArgument`、`SlotSourceArgument`、`ResourceOrIdArgument`、`world/level/storage/loot`、`advancements/predicates`、`world/item/slot`。

## Goals / Non-Goals

**Goals:** 语法树、权限、反馈、报错、返回值照 26.3；官方 jar 里的战利品表都读得进来、掷得出来。

**Non-Goals:** 换掉挖方块、打生物用的两套掉落；附魔和药水的效果；大多数组件的画面。

## Decisions

**D1 组件放在哪。** `Stack` 加 `comps: u32`，是一张内部化表的编号，0 是没有。表里是 `DataComponentPatch`：组件名 → 值（NBT）或“去掉”。同样的补丁只存一份，所以比编号就是比内容，`Stack` 仍是 `Copy`。`damage` 仍用原字段，名字的纯文字仍用 `title`，画面和铁砧不用改；名字带颜色时原样的组件另存在补丁里，铁砧改过名以后以 `title` 为准。没有把 `title` 改成“名字加组件”的编号，因为十几处用 `title != 0` 判断有没有名字。

**D2 默认组件。** 从原版导出每种物品的默认组件（官方 jar 的数据生成报告），存 `crates/sim/data/vanilla_components.txt`，只留和多数物品不同的。补丁里和默认一样的值去掉（`PatchedDataComponentMap`）。引擎自己的物品按 `Stack::max`、`durability` 给 `max_stack_size`、`max_damage`。

**D3 组件的检查。** 组件名照原版注册表认，不认识的报 `arguments.item.component.unknown`。起作用的几个组件和 `enchantments`、`custom_data`、`container` 查写法，不对报 `arguments.item.component.malformed`；其余的只存，不查。附魔认原版 43 个名字：组件只是数据，战利品表的条件看得到（`sfm:saw/action/break/silk_touch` 靠它掷出精准采集的掉落）；`enchant` 命令照“注册表是空的”报错。

**D4 新的战利品引擎。** 放在 `commands/loot/`，不扩充 `loot.rs`：两边的要求相反，`loot.rs` 的规格要求不支持的写法整张表作废、随机数由调用方给，这里要组件、实体、位置、记分板、随机序列。解析成闭包树（条件、数、函数、条目各一种），解析时就查出写错的。随机数用 `levelgen::RandomSource`，表有 `random_sequence` 时用 D8（`commands-scoreboard`）的随机序列，所以同一个世界种子掷出来和原版一样。两套引擎并存记进 `debt.md`。

**D5 从哪里读。** 次序是官方 jar、模组 jar、世界的数据包，后面的盖前面的。`Commands::new` 多一个参数：官方 jar 的路径。官方 jar 的只记下有哪些 id，用到时才解析；数据包的打开世界时就解析，写错的写警告并跳过。没有官方 jar 时原版的表不存在，报 `argument.resource_or_id.no_such_element`。

**D6 引擎没有的东西在表里。** 条目是原版有、引擎没有的物品：照样占权重、照样掷随机数，掉落里没有它。原版有、引擎没有的药水、乐器、附魔：函数照做，把组件写上。`exploration_map` 原样返回空地图。引擎答不出来的条件（结构、环境属性）不成立。

**D7 槽。** `slots.rs`：槽名 → 原版的槽编号，再由各种实体认编号。玩家：0..35 主栏、98/99 手、100..103 护甲、200..226 末影箱（`Level::ender`）、499 光标、500..503 合成格（这两样宿主没有界面时没有）。生物：98..106 是装备，存进 `Commands::extra` 的 `equipment`，和 `data` 命令同一份；主手引擎有字段的仍写字段。掉落物、`item_display` 的 0 号。槽来源的六种照 `SlotSources`。

**D8 条件和谓词。** 实体谓词先算出实体的 NBT 和引擎的字段再比；`flags`、`location`、`equipment`、`slots`、`team`、`nbt`、`vehicle`、`passenger`、`distance`、`periodic_tick`、`type_specific/player` 做，引擎没有的（`effects` 里没有的效果、统计、进度）照“没有”算。进度等 `advancements` 做了接上。

**D9 `item`、`loot`。** 照 `ItemCommands`、`LootCommand`。`loot … mine` 的工具不给是空手；挖的表用方块 id 找 `<命名空间>:blocks/<名字>`，没有报 `commands.drop.no_loot_table.block`；引擎自己的方块没有表文件时用 `Rules::drops`。`kill` 的表是 `<命名空间>:entities/<名字>`，羊、哞菇这类照原版按变种。`replace block` 的个数照原版：参数名写成了 `slot`，但能用，照搬。

**D10 `LootTable`。** `BlockEntity` 加 `loot: Option<(表, 种子)>`。玩家打开、`item`、`loot`、`execute if items` 碰到容器时照 `RandomizableContainer.unpackLootTable` 装好并去掉；`data get block` 不装，读得到 `LootTable`。漏斗、破坏方块也要先装。打开时装由命令引擎做，`Game` 打开容器的那一处调一次。

**D11 `recipe`。** 配方 id 和每条有几个显示从原版导出 `crates/sim/data/vanilla_recipes.txt`，加上模组 jar 和数据包的 `recipe/`。已学会的记在玩家的命令数据里，随存档。合成时规则 `limited_crafting` 是真的话只能合成学会的；引擎的配方没有 id，用产物加合成格里的材料去对原版的配方（导出时一起写了材料），对不上原版配方的不限制。

**D12 粒子参数。** 照 `ParticleTypes` 里带参数的：`block`、`item`、`dust` 等按 SNBT 读，写错报 `particle.invalidOptions`；画的时候引擎有对应画法的用上（方块和物品的贴图、颜色），没有的按不带参数的画。

## Risks / Trade-offs

- [补丁内部化以后不释放，数据包每刻写新的 `custom_data` 会一直涨] → 用哈希表找，不会变慢；内存记 `debt.md`，给出一小时涨多少的估计。
- [`Stack` 多一个字段，别处写全字段的字面量要改] → 编译器会指出来，只有 `jvmbridge` 一处。
- [表里的写法很多，可能有漏] → 本机测试把官方 jar 的 1447 张表、3 个谓词全部解析一遍、各掷几次；另从原版导出一批固定种子的掷法来比。

## Migration Plan

存档的物品多 `components`（没有就是空），旧存档读得了。
