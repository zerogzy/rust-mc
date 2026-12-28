# biome-spawns Specification

## Purpose

有群系的世界里动物怎么自然生成：照原版 26.3，名单按所在的群系取，结构和模组的群系修改器照样起作用。没有群系的世界（真实地球、超平坦）按气候带，见 `entity-types`。

## Requirements

### Requirement: 群系的名单

有群系的世界 SHALL 从官方 jar 读每个群系的生成名单，按 `MobCategory` 分开，权重、一群几只和次序都和 jar 里的一样。引擎没有的生物 SHALL 留在名单里占着权重，抽中时什么也不生成。

#### Scenario: 和官方 jar 一样

- **WHEN** 对官方 jar 里每个群系，把建好的名单和 `worldgen/biome/<群系>.json` 的 `spawns_by_category` 逐项比
- **THEN** 分类、类型名、权重、最少最多几只、次序全部相同，`spawn_costs` 和放动物的概率也相同

#### Scenario: 没有怪物的群系

- **WHEN** 取 `minecraft:mushroom_fields` 和 `minecraft:deep_dark` 的 `monster` 名单
- **THEN** 两个都是空的

#### Scenario: 抽中引擎没有的生物

- **WHEN** 一个群系的 `creature` 名单只有 `minecraft:horse`，在全是草方块的世界里放 200 个区块的动物
- **THEN** 一只也没有

### Requirement: 按所在的群系生成

有群系的世界里，区块第一次进范围时放的动物 SHALL 照原版 `spawnMobsForChunkGeneration`，之后的自然生成 SHALL 照 `spawnCategoryForChunk`：种类从那一格的群系的名单里按权重抽。

#### Scenario: 两个群系各生各的

- **WHEN** x < 0 是只生成羊的群系，x ≥ 0 是只生成猪的群系，地面全是草方块，把周围的区块都放一遍动物
- **THEN** x < 0 的区块里只有羊，x ≥ 0 的只有猪，两边都不是零

#### Scenario: 走开再回来

- **WHEN** 同一个种子放两次同一个区块的动物
- **THEN** 种类、只数、位置都一样

#### Scenario: 动物的上限

- **WHEN** 一个玩家周围已经有 10 只会自然消失的动物，再走 4000 刻
- **THEN** 自然生成没有加一只 `creature`

#### Scenario: 离玩家太近

- **WHEN** 只有玩家 24 格以内有草方块，别处是水，走 40000 刻
- **THEN** 自然生成没有放一只

### Requirement: 结构换掉名单

结构文件写了 `spawn_overrides` 的，在它的范围里每刻的自然生成 SHALL 用它给那个分类写的名单代替群系的；`bounding_box` 是 `piece` 时范围是逐片的包围盒，是 `full` 时是整个结构的包围盒；名单是空的就不许生成。没写的分类、区块生成时放的动物 SHALL 照旧用群系的名单。

#### Scenario: 逐片的

- **WHEN** 只有羊的群系里有一个结构，`creature` 写的是 `piece`、只有猪，它的片占着 x ≥ 0 那一半，走 24000 刻
- **THEN** x ≥ 0 只生出猪，x < 0 只生出羊，两边都不是零

#### Scenario: 空的名单不许生成

- **WHEN** 只有羊的群系整个在一个结构的包围盒里，`creature` 写的是 `full`、空的名单，走 24000 刻
- **THEN** 一只也没有

#### Scenario: 群系里没有的分类

- **WHEN** 群系的名单全是空的，结构给 `ambient` 写了猪，走 24000 刻
- **THEN** 生出了猪

#### Scenario: 数据包里的结构

- **WHEN** 数据包的一个拼图式结构写了 `spawn_overrides`
- **THEN** 它的包围盒碰到的每个区块都查得到它，盒子和起点的片一样，没碰到的区块查不到；装包之前就生成过的列查不到

### Requirement: 群系修改器按真正的群系

有群系的世界里，`neoforge:add_spawns`、`neoforge:remove_spawns` 和模组登记的修改器类型 SHALL 按群系名和群系标签生效；标签 SHALL 包括官方 jar、模组 jar 和 NeoForge 自带的 `c:` 标签。先做完全部添加，再做删除。

#### Scenario: 企鹅只在下雪的群系

- **WHEN** 修改器包含 `#c:is_snowy`，排除 `#c:is_forest`、`#c:is_mountain`、`#c:is_nether`
- **THEN** `minecraft:snowy_plains`、`minecraft:ice_spikes`、`minecraft:snowy_beach`、`minecraft:snowy_taiga` 的 `creature` 名单末尾有企鹅，`minecraft:plains`、`minecraft:taiga`、`minecraft:jagged_peaks` 没有

#### Scenario: 删掉一种

- **WHEN** `neoforge:remove_spawns` 对 `#minecraft:is_forest` 删 `minecraft:sheep`
- **THEN** `minecraft:forest` 的名单里没有羊，`minecraft:plains` 的羊还是权重 12
