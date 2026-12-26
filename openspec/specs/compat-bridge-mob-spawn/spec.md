# compat-bridge-mob-spawn Specification

## Purpose

走兼容桥的模组生物怎么自然生成：jar 登记的生成位置规则、jar 里的群系修改器（数据文件和模组自己的类型）怎么读、怎么生效，读不出来时怎么处理。

## Requirements

### Requirement: 刷怪蛋和物品页

jar 注册的 `SpawnEggItem`（属性里 `spawnEgg(type)` 指着走桥的生物类型）SHALL 成为引擎里这个类型的刷怪蛋：对着方块右键放出一只。`BuildCreativeModeTabContentsEvent` SHALL 对刷怪蛋那一页发一次，监听里 `accept` 的物品加进这一页；别的页 SHALL 不发。

#### Scenario: 放出来

- **WHEN** 玩家拿着 `rmc_test_mobs:hopper_spawn_egg` 对着地面右键
- **THEN** 那一格上面多了一只 `rmc_test_mobs:hopper`

#### Scenario: 物品页

- **WHEN** 测试模组监听 `BuildCreativeModeTabContentsEvent`，`getTabKey() == CreativeModeTabs.SPAWN_EGGS` 时 `accept` 它的刷怪蛋
- **THEN** 刷怪蛋那一页里有 `rmc_test_mobs:hopper_spawn_egg`

### Requirement: 声音

jar 注册的 `SoundEvent` SHALL 能当叫声：类型的叫声是它的全名，声音文件照 jar 的 `sounds.json` 找。

#### Scenario: 叫声的名字

- **WHEN** `hopper` 的 `getAmbientSound` 幼年返回 `rmc_test_mobs:hopper.baby`、成年返回 `rmc_test_mobs:hopper.say`，`getHurtSound` 返回 `rmc_test_mobs:hopper.hurt`
- **THEN** 这个类型的叫声：平时 `rmc_test_mobs:hopper.say`、幼年 `rmc_test_mobs:hopper.baby`、受伤 `rmc_test_mobs:hopper.hurt`

### Requirement: 生成规则

`RegisterSpawnPlacementsEvent.register` 给类型登记的位置类型、高度图、谓词、合并方式 SHALL 成为引擎里这个类型的生成规则。引擎自然生成选位置时 SHALL 调谓词，谓词拿到的世界能读方块状态和亮度（`getRawBrightness`）；谓词返回假的位置 SHALL 不生成。

#### Scenario: 谓词

- **WHEN** `hopper` 登记 `ON_GROUND`、`MOTION_BLOCKING_NO_LEAVES`、谓词"脚下是草方块且亮度大于 8"、`AND`
- **THEN** 脚下草方块、亮度 15 的位置谓词是真；脚下草方块、亮度 4 是假；脚下石头、亮度 15 是假

### Requirement: 群系修改器

jar 用 `DeferredRegister` 给 `NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS` 登记的 `MapCodec` SHALL 能读数据包 `neoforge/biome_modifier/` 下类型是它的 json；读出来的 `BiomeModifier` 在 `ADD` 阶段的 `modify` 里 `addSpawn` 的项 SHALL 进引擎的自然生成名单。`HolderSet<Biome>.contains` SHALL 照引擎的群系对应回答。读不出来或 `modify` 抛异常时这一份 SHALL 不生效，写一条带文件名或类型名的警告。

#### Scenario: 加进名单

- **WHEN** 测试模组的修改器有两个字段 `biomes`（`Biome.LIST_CODEC`）和 `spawn`（`Weighted.codec(SpawnerData.CODEC)` 的单项或列表），json 写 `biomes: "#minecraft:is_forest"`、`spawn: {type: "rmc_test_mobs:hopper", weight: 5, count: {type: "minecraft:uniform", min_inclusive: 1, max_inclusive: 3}}`
- **THEN** 对在 `#minecraft:is_forest` 里的群系，名单里多一项 `hopper`，权重 5、数量 1 到 3；不在里面的群系没有这一项

#### Scenario: json 缺字段

- **WHEN** json 里没有 `spawn`
- **THEN** 名单没有变化，日志里有一条警告，带 `rmc_test_mobs:` 开头的类型名
