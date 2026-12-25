## MODIFIED Requirements

### Requirement: 注册生成器和世界预设

引擎和模组 SHALL 能登记区块生成器类型（照 26.3 `BuiltInRegistries.CHUNK_GENERATOR`）和世界预设（照 26.3 `WorldPreset`：主世界的维度类型加生成器和它的设置）。引擎自带的预设 SHALL 是 `minecraft:normal` 和超平坦。同一个 id 登记两次、预设用了没登记的生成器，SHALL 在启动时报错。

#### Scenario: 自带的预设

- **WHEN** 不装模组，列出世界预设
- **THEN** 依次是 `minecraft:normal`、`minecraft:flat`，第一个是默认的

#### Scenario: 模组加一个预设

- **WHEN** 测试模组登记生成器 `rmc_test_gen:slab`（y = 5 整层石头，别处空气）和用它的预设 `rmc_test_gen:slab_world`，维度类型最低 −16、高 64；按这个预设建地形，生成区块 (0, 0)
- **THEN** y = 5 整层是石头，y = 4 和 y = 6 是空气，世界最低 −16、最高的一格 47

#### Scenario: 登记两次

- **WHEN** 一个模组两次登记生成器 `slab`
- **THEN** 启动报错，报错里有 `rmc_test_gen:slab`

#### Scenario: 没登记的生成器

- **WHEN** 一个模组的预设用生成器 `nobody:gen`
- **THEN** 启动报错，报错里有 `nobody:gen` 和这个预设的 id

### Requirement: 新建世界时选预设

新建世界界面的地图类型按钮 SHALL 按登记的顺序轮换所有预设。默认 SHALL 是 `minecraft:normal`。

#### Scenario: 轮换

- **WHEN** 装着真实地球模组，打开新建世界界面，连按三次地图类型
- **THEN** 一开始是 `minecraft:normal`，依次选中超平坦、`real_earth:earth`、`minecraft:normal`

#### Scenario: 按选的预设建

- **WHEN** 选 `minecraft:normal`、种子 12345，建世界
- **THEN** 打开的世界最低高度是 −64，存档里的预设是 `minecraft:normal`

## ADDED Requirements

### Requirement: 预设和生成器的别名

模组 SHALL 能给生成器类型和世界预设登记别名，规矩照 NeoForge `BaseMappedRegistry.addAlias`、`resolve`：名字本身登记过就用它，没有才看别名，可以接好几层；同一个别名指向两个不同的名字、绕成圈，SHALL 在启动时报错。

#### Scenario: 按别名找

- **WHEN** 别名 `old:a` 指向 `old:b`，`old:b` 指向登记过的 `rmc_test_gen:slab_world`，查预设 `old:a`
- **THEN** 得到 `rmc_test_gen:slab_world`

#### Scenario: 名字本身登记过

- **WHEN** 给已经登记的 `minecraft:flat` 登记别名，指向 `rmc_test_gen:slab_world`，查预设 `minecraft:flat`
- **THEN** 得到 `minecraft:flat`

#### Scenario: 指向两个名字

- **WHEN** `old:a` 先指向 `minecraft:flat`，再指向 `minecraft:normal`
- **THEN** 启动报错，报错里有 `old:a`

#### Scenario: 绕成圈

- **WHEN** `old:a` 指向 `old:b`，`old:b` 指向 `old:a`
- **THEN** 启动报错，报错里有 `old:a` 和 `old:b`
