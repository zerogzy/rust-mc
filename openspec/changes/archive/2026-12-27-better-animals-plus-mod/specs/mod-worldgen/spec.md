## MODIFIED Requirements

### Requirement: 生成项的群系修改器

引擎 SHALL 认 `neoforge:add_spawns`（`biomes`、`spawners` 一项或一串）和 `neoforge:remove_spawns`（`biomes`、`entity_types`），语义照 NeoForge 26.3。引擎原有的种类写 `minecraft:<名字>`。某个气候带的名单被删空时，那里 SHALL 不自然生成生物，SHALL NOT 出错。

#### Scenario: 不写代码加生成项

- **WHEN** 测试模组注册了实体类型 `rmc_test_g:critter`，没有登记群系修改器类型；jar 里 `neoforge:add_spawns` 给 `#c:is_snowy` 加 `critter`、权重 7、一群 2～3 只
- **THEN** 寒冷带的名单是原有 2 项后面多一项 `critter` 权重 7，一群 2～3 只；另外四个带不变

#### Scenario: 删掉原有的种类

- **WHEN** `neoforge:remove_spawns` 从 `#minecraft:is_overworld` 删 `minecraft:sheep`
- **THEN** 五个带的名单里都没有绵羊，其余各项的先后和权重不变

#### Scenario: 名单删空

- **WHEN** 寒冷带原有的两种（`minecraft:fox`、`minecraft:sheep`）都删掉，在寒冷带自然生成 2000 刻
- **THEN** 没有出错，一只也没有生成

#### Scenario: Waddles 的修改器不受影响

- **WHEN** 装 Waddles 0.15.0 的 jar（修改器类型是它自己的 `waddles:penguin_spawn`，`Phase.ADD` 时在 `includeBiomes`、不在 `excludeBiomes` 就加）
- **THEN** 寒冷带是原有 2 项后面多一项企鹅、权重 10、一群 1～4 只，另外四个带没有企鹅，没有关于这个修改器的警告

