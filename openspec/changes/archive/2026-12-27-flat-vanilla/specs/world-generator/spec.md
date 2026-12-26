## REMOVED Requirements

### Requirement: 现有两种世界不变

**Reason**: 用户 2026-12-26 定了超平坦照原版。
**Migration**: 真实地球的场景和原来那片平地搬到「厚平地和真实地球不变」；超平坦见「超平坦照原版」。

## ADDED Requirements

### Requirement: 超平坦照原版

预设 `minecraft:flat` SHALL 照 26.3 `FlatLevelSource`：维度类型是 `minecraft:overworld`，从世界最低一层往上铺设置里 `layers` 写的方块，默认是 1 层基岩、2 层泥土、1 层草方块。层里有不认识的方块、层数比世界还高时 SHALL 报错。

#### Scenario: 默认的层

- **WHEN** 按预设 `minecraft:flat` 建地形，生成区块 (0, 0) 和 (−3, 7)
- **THEN** y = −64 是基岩，−63 和 −62 是泥土，−61 是草方块，往上到 319 都是空气

#### Scenario: 设置里的层

- **WHEN** 把 `layers` 换成 17 层石头、3 层沙子，建地形
- **THEN** y = −64 到 −48 是石头，−47 到 −45 是沙子，往上是空气

#### Scenario: 不对的层

- **WHEN** `layers` 里写 `nobody:block`，或者写 385 层石头
- **THEN** 建不出地形，报错里分别有 `nobody:block` 和 385

### Requirement: 厚平地和真实地球不变

真实地球和厚平地（`rmc:thick_flat`，自测和测试用）SHALL 每一格和以前一样。厚平地 SHALL 按名字找得到，但不在新建世界界面里列出。

#### Scenario: 厚平地

- **WHEN** 按预设 `rmc:thick_flat` 建地形，生成区块 (0, 0) 和 (−3, 7)
- **THEN** 世界是 0 到 2047，y = 0 是基岩，1 到 59 是石头，60 到 62 是泥土，63 是草方块，64 往上是空气

#### Scenario: 真实地球的代码

- **WHEN** 用平地代替地球数据（地面 y = 200、石头、气候 `Cfb`），生成区块 (0, 0) 并把地底全放出来
- **THEN** 逐方块的哈希和改动前记下的一样

## MODIFIED Requirements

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

#### Scenario: 新的超平坦

- **WHEN** 建 `minecraft:flat` 的世界，存档，再打开
- **THEN** 存档里有预设 `minecraft:flat` 和三种层；再打开高度是 −64 到 319，y = −64 是基岩，−61 是草方块
