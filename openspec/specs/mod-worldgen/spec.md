# mod-worldgen Specification

## Purpose

模组往世界里加矿石和别的地物：登记地物类型，从 jar 读地物、放置和 NeoForge 自带的群系修改器；生成结果确定，已经生成过的区块不变。

## Requirements

### Requirement: 登记地物类型

模组 SHALL 能登记地物类型（照 26.3 `Registries.FEATURE_TYPE`）：给一个解析 json 的函数，得到能在给定位置放方块的地物。放的时候 SHALL 能读地形方块、查地面高度、写原点所在区块周围 3×3 个区块以内的方块。

#### Scenario: 自定义地物放在地面上

- **WHEN** 测试 jar 的地物类型是 `rmc_test_g:pillar`、`height` 为 3、`arm` 为 0，放置修饰器为空，用 `neoforge:add_features` 加到 `#minecraft:is_overworld`；在地面 y = 100 的平地生成区块 (0, 0)
- **THEN** (0, 101, 0)、(0, 102, 0)、(0, 103, 0) 是 `rmc_test_g:pillar`，(0, 104, 0) 是空气

#### Scenario: 伸进旁边的区块

- **WHEN** 同上，`arm` 为 20（柱顶往 −x 方向横伸 20 格），并且只在原点区块是 (0, 0) 时放（配置 `only`），生成区块 (0, 0)、(−1, 0)、(−2, 0)
- **THEN** x 从 −16 到 0 的柱顶那一层 (y = 103, z = 0) 都是 `rmc_test_g:pillar`；x = −17 到 −20 是空气（超出 3×3 的写入不生效）

#### Scenario: 同一个类型登记两次

- **WHEN** 一个模组两次登记类型 `pillar`
- **THEN** 启动报错，报错里有 `rmc_test_g:pillar`

#### Scenario: 没人登记的类型

- **WHEN** jar 里 `worldgen/feature/odd.json` 的 `type` 是 `nobody:thing`
- **THEN** 启动成功，有一条警告同时含 `nobody:thing` 和 `worldgen/feature/odd.json`

### Requirement: 从 jar 读地物和放置

启动时引擎 SHALL 读各模组 jar 的 `data/<命名空间>/worldgen/feature/*.json` 和 `data/<命名空间>/worldgen/placed_feature/*.json`，格式照 26.3 `Feature.DIRECT_CODEC`、`PlacedFeature.DIRECT_CODEC`。放置里的 `feature` 可以写 id，也可以直接写地物。读不了、引用不到、有不认识的内容的文件 SHALL 各写一条含文件路径的警告后跳过，别的文件照常。

#### Scenario: 不认识的放置修饰器

- **WHEN** 一个放置的修饰器里有 `minecraft:heightmap`，另一个放置只有认识的修饰器，两个都加到主世界
- **THEN** 有一条警告同时含 `minecraft:heightmap` 和前一个文件的路径；前一个地物不生成，后一个照常生成

#### Scenario: 方块没注册

- **WHEN** 一个 `minecraft:ore` 的 `targets` 里 `state` 写 `rmc_test_g:missing`
- **THEN** 启动成功，有一条警告同时含 `rmc_test_g:missing` 和这个文件的路径

#### Scenario: 旧目录

- **WHEN** jar 里有 `data/rmc_test_g/worldgen/configured_feature/old.json`
- **THEN** 启动成功，有一条警告含 `configured_feature`，这个文件不起作用

#### Scenario: 放置里直接写地物

- **WHEN** 放置的 `feature` 是一个 `rmc_test_g:marker` 的对象，不是 id
- **THEN** 生成的区块里有 `rmc_test_g:marker`

### Requirement: 放置修饰器

引擎 SHALL 认 `minecraft:count`、`minecraft:height_range`、`minecraft:in_square`、`minecraft:rarity_filter`、`minecraft:biome`，按列出的先后走，语义照 26.3 同名的类。高度 SHALL 按引擎自带的矿的规矩换算：原版 y 63 到 −64 对应地面往下 127 格，地面不到 127 格高时按比例压缩。

#### Scenario: 个数和水平分布

- **WHEN** `rmc_test_g:marker` 的修饰器是 `count` 5、`in_square`、`height_range`（`uniform`，`absolute` −40 到 −20），在地面 y = 127 的平地生成 256 个区块
- **THEN** 每个区块的 `marker` 不多于 5 个，总数在 1270 到 1280 之间；x、z 方向 16 个位置每个都出现过

#### Scenario: 高度范围

- **WHEN** 同上
- **THEN** 所有 `marker` 的 y 都在 24 到 44 之间，24 和 44 都出现过

#### Scenario: 梯形分布

- **WHEN** `height_range` 换成 `trapezoid`、`absolute` −40 到 0，生成 1024 个区块、每个区块 5 个
- **THEN** y 都在 24 到 64 之间，中间 10 格（39 到 48）里的个数是最边上 10 格（24 到 33）的 2 倍以上

#### Scenario: 地面不够高时压缩

- **WHEN** 地面 y = 63，`uniform`、`absolute` −64 到 63
- **THEN** 所有 `marker` 的 y 在 1 到 63 之间，最高的在 60 以上，最低的在 4 以下

#### Scenario: 稀有度

- **WHEN** 修饰器是 `rarity_filter`（`chance` 4）、`in_square`、`height_range`，生成 1024 个区块
- **THEN** 有 `marker` 的区块在 200 到 312 个之间

### Requirement: 矿石

地物类型 `minecraft:ore` SHALL 照 26.3 `OreFeature`：`targets`（`target` 用 `RuleTest`，`state` 可以写方块名或带属性的对象）、`size`（0 到 64）、`discard_chance_on_air_exposure`。地面往下超过 127 格的深处 SHALL 和最深处一样有矿。

#### Scenario: 数量和高度

- **WHEN** `rmc_test_g:ore` 的 `size` 为 9，`targets` 是 `tag_match` `minecraft:stone_ore_replaceables`，放置是 `count` 10、`in_square`、`height_range`（`trapezoid`，`absolute` −24 到 56）、`biome`，在地面 y = 127 的平地生成 256 个区块并把地底全放出来
- **THEN** 平均每个区块有 30 到 90 个 `rmc_test_g:ore`，y 都在 35 到 125 之间；`count` 改成 20 时总数是原来的 1.8 到 2.2 倍

#### Scenario: 只换掉目标方块

- **WHEN** 同上
- **THEN** 每一格要么和不装模组时一样，要么原来是石头、现在是 `rmc_test_g:ore`

#### Scenario: 露在空气里的丢掉

- **WHEN** `discard_chance_on_air_exposure` 为 1，高度范围包括地面，地面是石头
- **THEN** 没有一个 `rmc_test_g:ore` 的六个面贴着空气；改成 0 时至少有一个贴着空气

#### Scenario: 很深的地底

- **WHEN** 地面 y = 600，矿的高度是 `uniform`、`above_bottom` 0 到 `absolute` 15
- **THEN** y 在 100 到 400 之间有 `rmc_test_g:ore`；高度改成 `absolute` 0 到 `absolute` 15 时这一段一个也没有

### Requirement: 地物的群系修改器

引擎 SHALL 认 `neoforge:add_features`（`biomes`、`features`、`step`）和 `neoforge:remove_features`（`biomes`、`features`、可选的 `steps`），语义照 NeoForge 26.3 `BiomeModifiers`：先做完全部添加，再做删除。群系沿用五个气候带和它们的标签，五个带另外都算在 `minecraft:is_overworld` 里。`features` 和 `biomes` 可以写 id、`#标签` 或一串。一个气候带都没对上的修改器 SHALL 写一条警告。

#### Scenario: 只加到寒冷带

- **WHEN** `rmc_test_g:marker` 加到 `#c:is_snowy`
- **THEN** 气候代号 `ET` 的平地生成的区块里有 `marker`，`Cfb` 的没有

#### Scenario: 先加后删

- **WHEN** 文件名排在前面的修改器删 `#rmc_test_g:unwanted`（标签里是 `rmc_test_g:marker`），排在后面的加 `rmc_test_g:marker`
- **THEN** 生成的区块里没有 `marker`

#### Scenario: 只删指定步骤

- **WHEN** 地物加在 `underground_ores`，修改器删它、`steps` 写 `vegetal_decoration`
- **THEN** 地物照常生成

#### Scenario: 删掉自带的矿

- **WHEN** 修改器从 `#minecraft:is_overworld` 删 `minecraft:ore_coal_lower` 和 `minecraft:ore_coal_upper`
- **THEN** 生成的区块里没有 `coal_ore`，其余每一格除了原来是 `coal_ore` 的以外，要么不变，要么原来被煤占着、现在是别的矿或石头

#### Scenario: 群系名对不上气候带

- **WHEN** `biomes` 写 `minecraft:plains`
- **THEN** 启动成功，有一条警告含这个修改器文件的路径，地物不生成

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

### Requirement: 结果确定

同一个种子、同一批模组，生成结果 SHALL 逐格一样，和生成的先后、线程数、地底是一次放出来还是分几次放出来无关。没有模组登记地物、也没有修改器删地物时，生成结果 SHALL 和本变更之前逐格一样。

#### Scenario: 先后和线程不影响

- **WHEN** 装着矿石和 `arm` 为 12 的 `pillar`，8×8 个区块用 1 个线程按顺序生成一遍，再用 8 个线程倒着生成一遍
- **THEN** 两遍每个区块逐格一样

#### Scenario: 分次放出地底

- **WHEN** 同一个区块，一次在生成时就放出全部地底，另一次先生成、再一个区段一个区段乱序放出来
- **THEN** 两次逐格一样

#### Scenario: 多装一个模组不影响别的地物

- **WHEN** 在已有 `rmc_test_g:ore` 的基础上再加一个 `marker`
- **THEN** 除了变成 `marker` 的格子，每一格都和只有 `ore` 时一样

#### Scenario: 不装模组时不变

- **WHEN** 没有地物表，用固定的种子和地面高度放 64 列的矿
- **THEN** 结果的哈希等于本变更之前的代码算出的值

### Requirement: 已生成的区块不动

新加的地物 SHALL 只进还没生成过的区块。存档 SHALL 记下每个区块生成时有哪些地物；以后装的地物不进这些区块，以后删掉的自带矿在这些区块里照旧。当前存档格式缺少这份记录时，玩家改过的普通区块 SHALL 当作已经生成过。划出来的区块不算生成过。版本低于 4 的世界按 level-storage 拒绝打开。

#### Scenario: 后装的地物不进去过的区块

- **WHEN** 没有地物时新建世界、加载 (0, 0) 周围的区块、保存关闭；装上 `rmc_test_g:marker` 再打开，加载 (0, 0) 和从没去过的 (100, 100)
- **THEN** 区块 (0, 0) 和第一次逐格一样，区块 (100, 100) 里有 `marker`

#### Scenario: 再存再开还是一样

- **WHEN** 接着上一个场景保存关闭，再打开
- **THEN** (0, 0) 还是没有 `marker`，(100, 100) 和上次逐格一样

#### Scenario: 旧存档

- **WHEN** 当前格式的存档没有 `generated.json`，玩家改过区块 (3, 3) 的一格；装上 `marker` 打开
- **THEN** 区块 (3, 3) 没有 `marker`，玩家改过的那一格还在，没改过的区块 (5, 5) 里有 `marker`

#### Scenario: 记录坏了

- **WHEN** `generated.json` 和它的备份都是乱码
- **THEN** 世界照常打开，有一条警告含 `generated.json`，按缺少生成记录处理

### Requirement: 看得见模组的矿和地物

模组的矿石和地物 SHALL 在客户端画出来，贴图从模组的 jar 读。

#### Scenario: 挖开看见矿

- **WHEN** 带测试模组的 release 客户端跑 `--ui-test worldgen:ore`，在真实地球的地底挖开一条矿脉边上的石头
- **THEN** 退出码 0，截图里石壁上有测试矿石的贴图（洋红底上的黄块），没有缺失贴图

#### Scenario: 地面上的地物

- **WHEN** 跑 `--ui-test worldgen:pillar`
- **THEN** 退出码 0，截图里地面上立着测试地物
