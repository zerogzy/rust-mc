# biome-spawns

## ADDED Requirements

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

### Requirement: 群系修改器按真正的群系

有群系的世界里，`neoforge:add_spawns`、`neoforge:remove_spawns` 和模组登记的修改器类型 SHALL 按群系名和群系标签生效；标签 SHALL 包括官方 jar、模组 jar 和 NeoForge 自带的 `c:` 标签。先做完全部添加，再做删除。

#### Scenario: 企鹅只在下雪的群系

- **WHEN** 修改器包含 `#c:is_snowy`，排除 `#c:is_forest`、`#c:is_mountain`、`#c:is_nether`
- **THEN** `minecraft:snowy_plains`、`minecraft:ice_spikes`、`minecraft:snowy_beach` 的 `creature` 名单末尾有企鹅，`minecraft:plains`、`minecraft:taiga`、`minecraft:jagged_peaks` 没有

#### Scenario: 删掉一种

- **WHEN** `neoforge:remove_spawns` 对 `#minecraft:is_forest` 删 `minecraft:sheep`
- **THEN** `minecraft:forest` 的名单里没有羊，`minecraft:plains` 的羊还是权重 12
