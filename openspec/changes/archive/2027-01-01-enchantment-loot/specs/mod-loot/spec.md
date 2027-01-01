## MODIFIED Requirements

### Requirement: 函数和数值

`modifier` SHALL 认一个函数或函数的列表（按先后做），可以写在表、池、条目上，先做条目的，再做池的，最后做表的。支持 `minecraft:set_count`、`explosion_decay`、`limit_count`、`furnace_smelt`、`discard`、`set_item`、`sequence`、`apply_bonus`、`enchanted_count_increase`；后两种的等级照 26.3 算：`apply_bonus` 看工具上的，`enchanted_count_increase` 看打死它的那一个装备上的；没有这种附魔时是 0。函数自己的 `condition` 不成立时原样通过。数值支持常数、`uniform`、`binomial`、`from_float`、`from_int`、`add`、`sub`、`mul`、`min`、`max`。

#### Scenario: 双层台阶掉两个

- **WHEN** 表用 26.3 的写法：`set_count` 的 `count` 是 2，`condition` 是 `minecraft:match_block`，`blocks` 是这个方块，`state` 是 `{"on": "true"}`；分别挖掉 `on` 为真和为假的方块
- **THEN** 分别掉 2 个和 1 个

#### Scenario: 均匀分布的数量

- **WHEN** `set_count` 的 `count` 是 `{"type": "minecraft:uniform", "min": 2, "max": 4}`，掷 300 次
- **THEN** 每次掉 2、3 或 4 个，三种都出现过

#### Scenario: 加数量再封顶

- **WHEN** 条目上 `modifier` 的列表依次是 `set_count` 3、`set_count` 4 且 `add` 为真、`limit_count` 最多 5
- **THEN** 掉 5 个

#### Scenario: 三层的先后

- **WHEN** 条目上 `set_count` 1，池上 `set_count` 加 1，表上 `limit_count` 最多 1
- **THEN** 掉 1 个；去掉表上的，掉 2 个

#### Scenario: 烧过的

- **WHEN** 条目是 3 个生牛肉，带 `furnace_smelt`
- **THEN** 掉 3 个熟牛肉

#### Scenario: 没有附魔的加成

- **WHEN** 条目是 2 个泥土，带 `enchanted_count_increase`（`minecraft:looting`，每级 1）
- **THEN** 掉 2 个

#### Scenario: 三种时运的算法

- **WHEN** 条目是 2 个泥土，带 `apply_bonus`（`minecraft:fortune`），`formula` 分别是 `ore_drops`、`uniform_bonus_count`（倍数 2）、`binomial_with_bonus_count`（`extra` 3、概率 1），工具有时运 III，各掷 500 次
- **THEN** 分别掉 2、4、6、8 个之一，2～8 个，8 个

#### Scenario: 抢夺的加成和上限

- **WHEN** 条目是 2 个泥土，带 `enchanted_count_increase`（`minecraft:looting`，每级 1），打死它的剑有抢夺 III；再加上 `limit` 4
- **THEN** 掉 5 个；加了上限的掉 4 个

### Requirement: 条件

`condition` SHALL 认一个条件，可以写在池、条目、函数上，种类写在 `type` 里。支持 `minecraft:inverted`、`any_of`、`all_of`、`match_block`、`match_tool`、`survives_explosion`、`killed_by_player`、`table_bonus`、`random_chance_with_enchanted_bonus`、`neoforge:loot_table_id`；按附魔算概率的两种用真的等级，`match_tool` 的谓词认 `items` 和 `minecraft:enchantments`。条件 SHALL 可以写成引用 `minecraft:tool/can_silk_touch`、`minecraft:tool/can_shear`。`minecraft:random_chance` 只在方块以外的表和全局修改器里支持。用到不支持的条件、函数、条目、数值的表 SHALL 不掉东西，日志写一条含有表名和那个写法的警告。

#### Scenario: 组合条件

- **WHEN** 池的条件是 `all_of`：`inverted` 的「工具是铁镐」，和 `any_of` 的「工具是木棍」「工具是铁锹」
- **THEN** 拿木棍、铁锹挖掉东西；拿铁镐、空手挖不掉

#### Scenario: 爆炸里存活

- **WHEN** 池的条件是 `survives_explosion`，带半径 4 的爆炸炸掉这种方块 2000 次
- **THEN** 掉东西的次数在 400～600 之间；玩家挖掉的每次都掉

#### Scenario: 爆炸衰减

- **WHEN** 条目是 `set_count` 40 加 `explosion_decay`，带半径 4 的爆炸炸掉 200 次
- **THEN** 平均每次掉 8～12 个；玩家挖掉的每次掉 40 个

#### Scenario: TNT 不衰减

- **WHEN** 用 `survives_explosion` 的方块在 TNT 爆炸范围里被炸掉，重复 20 次
- **THEN** 每次都掉（26.3 `tnt_explosion_drop_decay` 默认关）

#### Scenario: 不支持的函数

- **WHEN** 一张方块表的 `modifier` 是 `minecraft:set_potion`
- **THEN** 挖掉不掉东西，日志里有一条同时含有表名和 `minecraft:set_potion` 的警告

#### Scenario: 要精准采集的模组方块

- **WHEN** 模组方块的表里条目的条件是引用 `minecraft:tool/can_silk_touch`，另一张是 `match_tool` 写着 `minecraft:silk_touch` 至少 1 级
- **THEN** 两种用精准采集的镐都掉，用没有附魔的都不掉

#### Scenario: 按等级的概率

- **WHEN** 条件是 `table_bonus`（`minecraft:fortune`，`chances` 是 0、0、0、1），工具有时运 III、时运 II
- **THEN** 时运 III 每次都掉，时运 II 都不掉
