## MODIFIED Requirements

### Requirement: 群系修改器

jar 用 `DeferredRegister` 给 `NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS` 登记的 `MapCodec` SHALL 能读数据包 `neoforge/biome_modifier/` 下类型是它的 json；读出来的 `BiomeModifier` 在 `ADD` 阶段的 `modify` 里 `addSpawn` 的项 SHALL 进引擎的自然生成名单。`HolderSet<Biome>.contains` SHALL 照引擎的群系对应回答。读不出来或 `modify` 抛异常时这一份 SHALL 不生效，写一条带文件名或类型名的警告。

#### Scenario: 加进名单

- **WHEN** 测试模组的修改器有两个字段 `biomes`（`Biome.LIST_CODEC`）和 `spawn`（`Weighted.codec(SpawnerData.CODEC)` 的单项或列表），json 写 `biomes: "#minecraft:is_forest"`、`spawn: {type: "rmc_test_mobs:hopper", weight: 5, count: {type: "minecraft:uniform", min_inclusive: 1, max_inclusive: 3}}`
- **THEN** 对在 `#minecraft:is_forest` 里的群系，名单里多一项 `hopper`，权重 5、数量 1 到 3；不在里面的群系没有这一项

#### Scenario: json 缺字段

- **WHEN** json 里没有 `spawn`
- **THEN** 名单没有变化，日志里有一条警告，带 `rmc_test_mobs:` 开头的类型名
