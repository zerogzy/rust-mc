# mod-loot Specification

## Purpose

模组 jar 里战利品表的写法照 MC 26.3 读：条目、数值、函数、条件；模组方块和模组实体按它掉东西；NeoForge 的全局战利品修改器。

## Requirements

### Requirement: 池和条目

`data/<命名空间>/loot_table/` 的表 SHALL 照 26.3 `LootTable`、`LootPool` 掷：每池先看条件，再掷 `rolls` 次，每次在展开出来的候选里按权重抽一条。条目支持 `minecraft:item`、`empty`、`tag`、`loot_table`、`alternatives`、`sequence`、`group`。掉出来的堆按最大堆叠数拆开，0 个的丢掉。

#### Scenario: 按权重抽

- **WHEN** 一池两条：钻石权重 1，泥土权重 3；用固定种子的随机数掷 4000 次
- **THEN** 每次恰好掉 1 个；钻石的次数在 900～1100 之间

#### Scenario: 权重 0 抽不到

- **WHEN** 一池两条：钻石权重 0，泥土权重 1，掷 100 次
- **THEN** 100 次都是泥土

#### Scenario: 备选条目

- **WHEN** 一条 `alternatives`，第一个子条目是钻石、条件是工具为铁镐，第二个是泥土、没有条件
- **THEN** 拿铁镐挖掉 1 个钻石，空手挖掉 1 个泥土

#### Scenario: 顺序和成组

- **WHEN** 两池各掷 1 次：一池是 `sequence`，子条目依次是泥土、条件不成立的钻石、石头；另一池是 `group`，子条目相同；各掷 200 次
- **THEN** `sequence` 只出过泥土，`group` 出过泥土和石头，两池都没有钻石

#### Scenario: 标签和嵌套的表

- **WHEN** 一池是 `tag` 条目，`items` 是 `#minecraft:planks`，`expand` 为假；另一池是 `loot_table` 条目，`value` 是同一个 jar 里掉 3 个木棍的表
- **THEN** 掉出标签里的每种物品各 1 个，和 3 个木棍

#### Scenario: 表绕回自己

- **WHEN** 表 A 嵌套表 B，表 B 掉 1 个泥土并嵌套表 A
- **THEN** 挖掉用表 A 的方块掉 1 个泥土，不卡死，日志里有一条警告

#### Scenario: 超过一组的拆开

- **WHEN** 一条 `minecraft:item` 是泥土，`set_count` 为 100
- **THEN** 掉出 64 个和 36 个两堆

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

### Requirement: 旧键不起作用

26.3 的编解码器不认 1.21 的 `conditions`、`functions`。这两个键里的 `minecraft:survives_explosion`、`minecraft:block_state_property`、`minecraft:set_count`、`minecraft:explosion_decay` SHALL 忽略，不写警告。

#### Scenario: 旧写法的双层台阶掉一个

- **WHEN** 表照小径 jar 的写法：`functions` 里 `set_count` 2 带 `block_state_property` 条件，加 `explosion_decay`；挖掉条件成立的方块
- **THEN** 掉 1 个，日志里没有关于这张表的警告

#### Scenario: 旧写法的爆炸条件

- **WHEN** 池的 `conditions` 是 `survives_explosion`，带半径 4 的爆炸炸掉 100 次
- **THEN** 每次都掉 1 个

#### Scenario: Macaw 的战利品表

- **WHEN** 读桥、门、栅栏、灯、小径、屋顶、楼梯、活板门 8 个试点 jar，它们的方块都登记了，空手挖掉每张表的方块的默认状态和（有 `type=double` 的）双层状态
- **THEN** 表的数量是 157、294、198、145、317、633、210、224；每次都恰好掉 1 个表里写的物品，没有关于战利品表的警告

### Requirement: 模组实体的战利品

模组实体死亡时 SHALL 按 `data/<命名空间>/loot_table/entities/<路径>.json` 掉东西，照 `LivingEntity.dropAllDeathLoot`：幼年的不掉，登记了不掉落的不掉。掷出来的东西在生物掉落事件的列表里。只读 `loot_table/`，不读老路径 `loot_tables/`。

#### Scenario: 杀掉掉东西

- **WHEN** 登记了要掉落的测试生物，它的表掉 2 个钻石；玩家打死一只成年的
- **THEN** 掉出 2 个钻石；订阅生物掉落事件的处理器看到的列表里有这 2 个

#### Scenario: 幼年的不掉

- **WHEN** 打死一只幼年的
- **THEN** 不掉钻石

#### Scenario: 要玩家打死

- **WHEN** 表的池条件是 `killed_by_player`
- **THEN** 玩家打死的掉，摔死的不掉

#### Scenario: 登记了不掉落

- **WHEN** 登记了不掉落的测试生物也有一张表，玩家打死它
- **THEN** 什么都不掉

#### Scenario: 老路径读不到

- **WHEN** 表放在 `data/<命名空间>/loot_tables/entities/` 下
- **THEN** 打死不掉东西，启动时有一条含有这个实体类型的 id 的警告

### Requirement: 全局战利品修改器

模组 SHALL 能在 `init` 里登记修改器的种类。`data/<命名空间>/loot_modifiers/` 下每个 json 是一个修改器，`type` 是登记的种类；`condition` 成立时交给它改战利品的列表。`priority` 大的先做，缺省 1000；一样大的按 id 排。方块、模组实体、原有生物的战利品都经过修改器。自带 `neoforge:add_table`（掷另一张表加进来，不再过修改器）。修改器出错时 SHALL 写一条含有它的 id 的错误，用它之前的列表接着做。

#### Scenario: 改一张表

- **WHEN** 测试模组登记种类 `double`（每堆数量乘 2），jar 里一个修改器用它，条件是 `neoforge:loot_table_id` 为 `minecraft:blocks/dirt`
- **THEN** 挖泥土掉 2 个泥土，挖橡木原木掉 1 个

#### Scenario: 先后

- **WHEN** 对同一张表，`priority` 2000 的修改器把数量加 1，缺省的把数量乘 2
- **THEN** 原来掉 1 个的掉 4 个

#### Scenario: 加一张表

- **WHEN** 一个 `neoforge:add_table` 把掉 3 个木棍的表加到 `minecraft:blocks/dirt`，另一个 `priority` 更大的把泥土表的数量乘 2
- **THEN** 挖泥土掉 2 个泥土和 3 个木棍

#### Scenario: 原有生物

- **WHEN** 一个 `neoforge:add_table` 的条件是 `minecraft:entities/cow`，加 1 个钻石；玩家打死一头成年牛和一只成年猪
- **THEN** 牛多掉 1 个钻石，猪不掉钻石

#### Scenario: 修改器出错

- **WHEN** 一个修改器 panic，后面还有一个乘 2 的
- **THEN** 游戏不退出，掉 2 个，日志里有一条含有出错的修改器 id 的错误

#### Scenario: 没有登记的种类

- **WHEN** jar 里一个修改器的 `type` 没有登记
- **THEN** 其他修改器照常，日志里有一条同时含有这个修改器的 id 和那个种类的警告
