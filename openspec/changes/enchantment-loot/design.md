# 设计

## Context

掉落有三条路：

- 引擎原有的 981 种方块用 `crates/sim/data/rules.json`。它是 `tools/方块导出/rules.py` 从官方表导出的，导出时去掉了精准采集的分支，时运当 0 级。
- 模组 jar 的表和注册到 `minecraft` 的模组方块、生物，用 `sim::loot` 解析，附魔一律当 0 级；不认引用的条件，官方表的精准采集正好写成引用，`official` 读到这种表会整张不用。
- 牛、猪、羊、鸡写死在 `Mobs::builtin_loot`。

`/loot` 用的 `commands::loot` 什么都认，但要命令的 `Ctx`，挖方块和生物死的地方拿不到。

## Goals / Non-Goals

目标：结果的分布照 26.3；没有附魔时掉落和速度都不变。
不做：掉落的随机序列和原版逐个对上（`random_sequence`），现在也没有；其余见 proposal。

## Decisions

### D1 扩展 `sim::loot`，不接 `commands::loot`

条件和函数只差几种，加在 `sim::loot` 里。接 `commands::loot` 要把命令库传进 `Edits`，挖每一格都要能拿到，改动大得多。

### D2 原有的方块：有附魔才用官方的表

读战利品表时，原有的方块里官方表提到附魔的（引用 `can_silk_touch`，或者写了 `minecraft:fortune`）也解析一份，单独放在 `enchanted`，只在有模组打开原版附魔（`Official`）时读。`block_loot` 看到工具上有附魔、这里有这种方块的表，就用它；别的情况照旧走 `rules.json`。
这样没有附魔时一个字都不变，多出来的只是看一眼 `Stack` 的组件编号是不是 0。
没有选重新导出 `rules.json`：那份内部写法表达不了等级，而且官方的表本来就能在本机读到。
表里用到不支持的写法时，这种方块写警告、照旧走 `rules.json`；测试要求 981 种里提到附魔的全部解析得了。

### D3 等级从哪来

- 工具的：`enchantment::read` 读物品上的组件，不用注册表。
- 打死它的那一个的：掷之前算好一份「附魔 → 最高等级」放进 `Deaths`。只看这种附魔管的格子，要注册表，`Mobs` 里有。玩家的装备每刻抄进 `Mobs.gear`（整套六格）：`Env` 里只有物品的名字，造它的地方又多，不往里加。
- 直接碰到它的（近战是打人的那一个，箭是箭）手里的附魔：只给 `smelts_loot` 用。箭没有装备，所以射死的不熟。
- 攻击的人是 `ATTACKING_ENTITY`，就是伤害的来源；摔死、烧死的没有，不看 `credit`。

### D4 引用的条件

只认官方 jar 里的两个：`minecraft:tool/can_silk_touch`、`minecraft:tool/can_shear`，写死成对应的 `match_tool`；别的引用照旧报不支持。`match_tool` 的 `predicates` 里只认 `minecraft:enchantments`（一种、一列或标签，`levels` 的上下限），别的键照旧报不支持。

### D5 原有的四种动物

`builtin_loot` 照官方表的次序补：先定个数，再看要不要烤熟，最后加抢夺的（`round(等级 × 0～1)`）。不改成读表：那样没有附魔时的随机数次序会变。

### D6 冰和蜜蜂

- 挖一窝龟蛋：每少一个蛋照常掉一次东西（`TurtleEggBlock.playerDestroy`），创造模式整窝没。
- 挖冰：`dig_as` 里留水之前看工具有没有 `prevents_ice_melting` 标签里的附魔。
- 蜂巢：物品带上 `minecraft:bees` 和蜂蜜的等级，照表里的 `copy_components`、`copy_state`；工具有 `prevents_bee_spawns_when_mining` 时不放蜜蜂出来、不惹附近的蜜蜂。放下时照物品还原。
- 蜜蜂记在 `Mobs::hives`，挖和放在 `Level` 里做，看不到。每刻生物走完以后，`Mobs::lend_hives` 把人附近 16 格以内的蜂巢抄给 `Level`；挖走的、放下的记在 `Level` 里，下一刻生物走之前 `Mobs::take_hives` 拿走。没抄到的蜂巢（手伸得比 16 格还远）照没有精准采集算，蜜蜂出来，不会丢也不会变多。冻结着（`/tick freeze`）时生物不走，这两步照做，存盘时才对得上。没有精准采集的，挖掉时发 `Event::Rouse`，当刻放出来。存盘之前（`session::save`）也对一次账，刚放下还没走一刻的蜜蜂才存得下来。
- 放下时照物品上的 `minecraft:block_state` 还原方块状态，对所有方块都算，不只蜂巢（`BlockItem.updateBlockStateFromTag`）；没有的属性不管。
- 物品的提示框照 26.3 写「蜜蜂：n / 3」和「蜂蜜：n / 5」，没有蜜蜂的蜂巢也写。

### D7 装备掉落的概率

`Effects` 认 `equipment_drops`（要分 `enchanted` 是攻击的还是挨打的）。`drop_gear` 对每件装备的概率先过「挨打的」、再过「攻击的」，次序照 `processEquipmentDropChance`；概率是 0 的不过。26.3 的 `Mob.dropCustomDeathLoot` 传给它的 `entity` 是打死它的那个，所以「挨打的」那一半看的也是打死它的那个的装备，条件里的 `this` 也是；照搬。

### D8 生成时附魔

`SpawnFinish::populate_default_equipment_enchantments`，名字照 26.3；僵尸、骷髅这些在穿完装备以后调。附魔提供器是打开世界时读的注册表，跟着附魔的注册表放在 `Enchantments` 里，认 `single`、`by_cost`、`by_cost_with_difficulty` 三种。挑附魔用已有的 `enchantment::select`；它要 `RandomSource`，从 `Mobs` 的随机数取一个种子。

## Risks / Trade-offs

- `rules.json` 和官方的表对同一种方块可能不一致（导出时有手工改的）→ 写一个测试：没有附魔时，两条路对全部提到附魔的方块在同样的随机数下掉的种类一样。
- 抄进 `Mobs.gear` 的装备晚一刻：同一刻里换手再打死，按换之前的算。和现在打人的附魔一样。
- 生成时附魔让怪物变强，是照原版的，玩家会感觉到，合并时说明。
