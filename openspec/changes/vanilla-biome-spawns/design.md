# 设计

对照：原版 26.3 `NaturalSpawner`、`MobSpawnSettings`、`MobSpawnSettingsModifier.Overlay`、`SpawnPlacements`、`SpawnPlacementTypes`、`LocalMobCapCalculator`、`PotentialCalculator`、`ServerChunkCache.tickChunks`、`NoiseBasedChunkGenerator.spawnOriginalMobs`、`Animal`/`Wolf`/`Fox` 的 `check…SpawnRules` 和 `finalizeSpawn`；NeoForge 26.3 `BiomeModifiers.AddSpawnsBiomeModifier`、`RemoveSpawnsBiomeModifier`、`NaturalSpawner.java.patch`。

## D1 名单从哪来

`world::biome::Biome` 多存一份 `spawns`：属性 `minecraft:gameplay/natural_mob_spawns`（直接写值，或者 `{"argument", "modifier": "overlay"}`；维度没有写这个属性，叠在空的上面就是它自己）和 `minecraft:gameplay/creature_world_gen_spawn_probability`（默认 0.1）。这一层只存名字和数字，不认识实体类型。

`sim::mob::biome_spawns::BiomeSpawns` 由它、群系修改器和实体类型表建成，第一次在这种世界里走一刻时建，`Mobs` 按 `Arc<Biomes>` 记着，一个世界一份。修改器先全部 ADD 再全部 REMOVE；`add_spawns` 按类型自己的分类加到末尾。

## D2 引擎没有的生物

名单里照样留着这一项和它的权重，种类记成没有。抽中时这一群什么也不放，和原版里抽中了它、我们画不出来一样；不把它的份额分给别的动物，否则热带草原的牛羊会比原版多。以后补上这种生物，别的数字不用动。

## D3 群系怎么问

`View` 加两个只读方法：`biome_at(p)`（`LevelReader.getBiome`）和 `biome_data()`。没有群系的世界两个都是 None，走原来的气候带那一套，一行不改。

NeoForge 自带的 `c:` 群系标签不在官方 jar、也不在模组 jar 里，以前真正的群系问 `#c:is_snowy` 总是"不在"。用 `tools/生物导出/群系标签.py` 从 `reference/NeoForge-26.3` 导成 `crates/world/data/neoforge_biome_tags.json`，排在模组标签前面。模组地物的 `#c:…` 在原版世界里也因此生效。气候带那一套不读它。

## D4 区块生成时放的动物

引擎的动物不随区块存，走远了删、走回来按种子重放同一群（现有做法，不改）。有群系的世界里，重放的这一群改成 `spawnMobsForChunkGeneration`：名单取区块西北角、世界最高处那一格的群系，随机数是 `WorldgenRandom.setDecorationSeed(种子, 区块最小 x, 最小 z)`，概率、`count`、4 次尝试、挪位置的次序都照原文。

## D5 每刻的自然生成

照 `tickChunks`：离玩家（到区块中心的水平距离）不到 128 格的区块里，分类逐个过全局上限（`max × 区块数 / 289`）和每个玩家的上限，再照 `spawnCategoryForPosition` 试。`creature` 每 400 刻一次，别的每刻。有意省掉的只有一件不影响结果的事：某个分类在所有群系里都没有引擎认识的种类时，这个分类整个跳过。现在装的模组都只加 `creature`，所以 400 刻里 399 刻不做事。

落脚检查照 `SpawnPlacementTypes`，规则照各自的 `check…SpawnRules`；模组类型用登记的放置类型、高度图和规则（以前没存，现在存进类型表）。`PathfinderMob.checkSpawnRules` 的 `getWalkTargetValue` 也照：动物脚下不是草方块时看当时的亮度，所以夜里雪地上不生成狼和狐狸。生物生成事件照旧触发。

## D7 结构换掉名单

照 `ChunkGenerator.getMobsAt`：先看这个区块的结构引用里谁写了 `spawn_overrides`、写没写这个分类，再看这一格在不在盒子里（`piece` 逐片看，`full` 看整个包围盒），在就用结构的名单，空的就是不许生成。只用在每刻的自然生成；`spawnMobsForChunkGeneration` 原文只看群系，不看结构。

不加存档：结构的起点本来就是按种子现算的，引用从起点推出来（`Structures::refs`）。每一列加载时在后台线程上算好 `SpawnBox`（绝大多数列是空的）跟着列放，走刻的线程只查，不会等起点。装包之前就生成过的列里没有这个结构，也不换名单（同 `locate` 的 `present`）。

D5 里"谁都不认识的分类整个跳过"还要看结构：去过的区块里有结构给这个分类写了引擎认识的种类，这个分类就照试。

官方 jar 的结构现在一个都不启用（terrain-structures），所以眼下只有数据包和模组 jar 的拼图式结构用得上；以后启用了，远古城市、试炼密室、前哨站不用再改。

## D6 不做的

- 牛猪鸡狼的群系变种、羊按群系的颜色：模型和同步都没有，不在这次范围。

## 测试

- 名单逐群系对照：测试自己读官方 jar 的 json，和建好的名单逐项比（本机那一半）。
- 逻辑用小的群系数据（几个假群系的 json）和 `modtest` 的世界，在 CI 上跑。
- 开销：`bench_hooks` 加一项有群系的自然生成，和原来那项同一条路线。
