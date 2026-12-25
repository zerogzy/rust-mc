# world-generator Specification

## Purpose

照原版 26.3 的世界生成器和世界预设：引擎和模组都能登记，新建世界时选一个预设，存档记下用的是哪个生成器。真实地球和超平坦是其中两个实现，地形和旧存档不变。

## Requirements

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

### Requirement: 现有两种世界不变

真实地球和超平坦 SHALL 经过生成器接口生成，每一格和改动前一样。

#### Scenario: 超平坦

- **WHEN** 按预设 `minecraft:flat` 建地形，生成区块 (0, 0) 和 (−3, 7)
- **THEN** y = 0 是基岩，1 到 59 是石头，60 到 62 是泥土，63 是草方块，64 往上是空气

#### Scenario: 真实地球的代码

- **WHEN** 用平地代替地球数据（地面 y = 200、石头、气候 `Cfb`），生成区块 (0, 0) 并把地底全放出来
- **THEN** 逐方块的哈希和改动前记下的一样

### Requirement: 新建世界时选预设

新建世界界面的地图类型按钮 SHALL 按登记的顺序轮换所有预设。默认 SHALL 是 `minecraft:normal`。

#### Scenario: 轮换

- **WHEN** 装着真实地球模组，打开新建世界界面，连按三次地图类型
- **THEN** 一开始是 `minecraft:normal`，依次选中超平坦、`real_earth:earth`、`minecraft:normal`

#### Scenario: 按选的预设建

- **WHEN** 选 `minecraft:normal`、种子 12345，建世界
- **THEN** 打开的世界最低高度是 −64，存档里的预设是 `minecraft:normal`

### Requirement: 存档记生成器

存档 SHALL 记预设 id、维度类型的 id 和高度、生成器类型和它的设置，用可以缺省的字段。没有这些字段的旧存档 SHALL 按原来的规矩当作真实地球或超平坦打开。生成器没有登记时 SHALL 不打开，报错里写明它的 id，存档文件不变。

#### Scenario: 存了再开

- **WHEN** 建 `minecraft:normal`、种子 12345 的世界，存档，再打开
- **THEN** 预设、最低高度、种子不变，区块 (0, 0) 逐方块一样

#### Scenario: 旧存档

- **WHEN** 打开 `world.json` 里没有新字段的两个世界：一个有选地数据，一个没有
- **THEN** 前一个是真实地球，后一个是超平坦，高度都是 0 到 2048；改过的方块都在

#### Scenario: 缺生成器

- **WHEN** 打开一个生成器写着 `gone_mod:gen` 的存档
- **THEN** 打不开，报错里有 `gone_mod:gen`；`world.json` 的内容不变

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
