# mod-poi Specification

## ADDED Requirements

### Requirement: 登记兴趣点类型

模组 SHALL 能在初始化时登记兴趣点类型（照 `PoiType`）：哪些方块状态算它、最多几个占位、走到多近算到了。同一个名字登记两次、写了没有注册的方块、一个方块状态属于两种类型时 SHALL 启动失败，报错信息里含有类型的名字。

#### Scenario: 同名登记两次

- **WHEN** 测试模组登记两次 `poi_a`，方块不一样
- **THEN** 启动失败，报错信息里含有 `poi_a`

#### Scenario: 没有的方块

- **WHEN** 测试模组登记 `poi_a`，方块写 `rmc_test_none:nothing`，没有模组注册过它
- **THEN** 启动失败，报错信息里含有 `poi_a` 和 `rmc_test_none:nothing`

#### Scenario: 一个状态两种类型

- **WHEN** 测试模组把同一个方块状态登记给 `poi_a` 和 `poi_b`
- **THEN** 启动失败，报错信息里含有 `poi_a` 和 `poi_b`

### Requirement: 记录跟着方块走

世界里每个登记过的方块状态 SHALL 有一条兴趣点记录。方块放下以后、下一次生物走刻时 SHALL 查得到；方块没了 SHALL 查不到；同一格换成同一种类型的另一个状态时，记录和占位 SHALL 不变（照 `updatePOIOnBlockStateChange`）。不经过放方块得来的（世界生成的），区块载入以后 SHALL 查得到。

#### Scenario: 放下和挖掉

- **WHEN** 放下测试模组的工作方块，走 1 刻；再换成石头，走 1 刻
- **THEN** 第一次在那一格查得到它的类型，第二次查不到

#### Scenario: 换状态不丢占位

- **WHEN** 工作方块被占了一个位，再把它换个朝向，走 1 刻
- **THEN** 记录还在，还是被占着

#### Scenario: 世界里本来就有的

- **WHEN** 一个区块生成出来就带着工作方块，它第一次进入生物的范围
- **THEN** 那一格查得到它的类型，没有被占

### Requirement: 占位和放开

占位 SHALL 当场生效：剩余占位数减 1，减到 0 时再按"有空位"查就查不到它。放开 SHALL 加回 1，不超过类型的上限（照 `PoiRecord`）。

#### Scenario: 只有一个位的

- **WHEN** 上限是 1 的兴趣点，两只生物在同一刻先后去占
- **THEN** 第一只占到，第二只占不到

#### Scenario: 多放开一次

- **WHEN** 没人占的、上限是 1 的兴趣点被放开一次，再被占两次
- **THEN** 第一次占到，第二次占不到

### Requirement: 按范围查

SHALL 能按类型、中心、半径、占用情况（有空位、有人占、都行）查兴趣点。算在范围里的是到中心的直线距离不超过半径的。SHALL 能要最近的一个，也能要由近到远的全部（照 `PoiManager.findClosest`、`findAllClosestFirstWithType`）。

#### Scenario: 范围的边上

- **WHEN** 离中心正好 48 格和 49 格各有一个，按半径 48 查
- **THEN** 只查到 48 格的那个

#### Scenario: 由近到远

- **WHEN** 离中心 3、10、20 格各有一个，近的那个已经占满，按"有空位"由近到远查
- **THEN** 依次是 10 格的、20 格的

### Requirement: 离村庄多远

区段里有属于标签 `#minecraft:village`、而且有人占的兴趣点时，这个区段 SHALL 算村庄中心。离村庄的距离 SHALL 是到最近的中心隔几个区段（斜着也算一步），超过 6 的都是 7；距离不超过 1 的 SHALL 算在村庄里（照 `sectionsToVillage`、`isVillage`）。

#### Scenario: 占了才算

- **WHEN** 一个区段里放下属于 `#minecraft:village` 的兴趣点，先没人占，再被占
- **THEN** 没人占时这个区段的距离是 7；占了以后是 0，斜着隔一个区段的是 1，隔 6 个的是 6，隔 7 个的是 7

#### Scenario: 放开就不算了

- **WHEN** 上面那个占位放开
- **THEN** 这个区段的距离又是 7

### Requirement: 随世界存档

兴趣点的位置、类型和剩余占位数 SHALL 随世界存档。没有这一项的旧存档 SHALL 照常读，记录在区块载入时补上。存档里认不得的类型 SHALL 跳过并写一条警告，别的记录 SHALL NOT 丢。

#### Scenario: 占位存了再读

- **WHEN** 两个工作方块，一个被占了，存档再读档
- **THEN** 被占的还是被占着，另一个有空位

#### Scenario: 存档时方块已经不在

- **WHEN** 存档里有一条记录，读回来以后那一格是石头
- **THEN** 区块载入以后那一格查不到兴趣点

#### Scenario: 旧存档

- **WHEN** 读一份没有兴趣点这一项的存档，世界里有一个工作方块
- **THEN** 读得出来，区块载入以后查得到它，没有被占

#### Scenario: 认不得的类型

- **WHEN** 存档里有一条 `gone_mod:thing` 的记录和一条认得的、被占着的记录
- **THEN** 读得出来，有一条警告含有 `gone_mod:thing`，认得的那条还是被占着
