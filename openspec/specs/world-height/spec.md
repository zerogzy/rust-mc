# world-height Specification

## Purpose

世界从哪一层到哪一层由维度类型决定，y 可以是负的；方块、光照、网格、存档和命令在负高度和别的高度一样用。真实地球和超平坦是 0～2048，原版世界是 −64～320。

## Requirements

### Requirement: 世界高度来自维度类型

每个世界 SHALL 有一个维度类型，给出最低高度 `min_y` 和总高 `height`，语义照 26.3 `DimensionType`、`LevelHeightAccessor`。真实地球和超平坦 SHALL 是 0 和 2048，原版世界 SHALL 是 −64 和 384。`min_y`、`height` 不是 16 的倍数、`height` 小于 16 或大于 2048 时 SHALL 报错。

#### Scenario: 原版世界的范围

- **WHEN** 取维度类型 `minecraft:overworld` 的高度
- **THEN** 最低是 −64，最高的一格是 319，共 24 个区段；−64 和 319 在范围内，−65 和 320 不在

#### Scenario: 现有世界的范围

- **WHEN** 取真实地球和超平坦世界的高度
- **THEN** 最低是 0，最高的一格是 2047

#### Scenario: 不对的高度

- **WHEN** 用 `min_y` −60、`height` 40、`height` 0、`height` 4096 各建一个维度类型
- **THEN** 四个都报错，报错里有不对的那个数

### Requirement: 负高度和别的高度一样用

在 `min_y` 小于 0 的世界里，读方块、改方块、光照、网格和区块流 SHALL 用世界坐标，负的 y 和正的 y 一样。范围以外 SHALL 改不了；最低高度以下读到基岩，最高高度以上读到空气，和现有世界一样。

#### Scenario: 列里读写负高度

- **WHEN** 在最低 −64、高 384 的列里把 y = −64、−1、0、319 各设成不同的方块
- **THEN** 四处读回来各是设的方块，它们上下的格子不变

#### Scenario: 范围外改不了

- **WHEN** 同一列里设 y = −65 和 y = 320
- **THEN** 列不变；y = −65 读到基岩，y = 320 读到空气

#### Scenario: 负高度的光

- **WHEN** 在 y = −20 的封闭空洞里放一个亮度 14 的光源
- **THEN** 光源那格方块光是 14，旁边一格是 13，天空光是 0

#### Scenario: 负高度的网格

- **WHEN** 在 y = −64 到 −49 的区段里只有一块石头，给这一列做网格
- **THEN** 这个区段有网格，网格原点的 y 是 −64

### Requirement: 负高度的改动能存能读

玩家改过的负高度方块 SHALL 写进存档，再打开时一样。现有世界的存档内容 SHALL 不变。

#### Scenario: 存了再读

- **WHEN** 在原版世界里把 y = −64、−33、−1、0、319 各放上不同的方块，存档、关掉、再打开
- **THEN** 五处都是放的方块

#### Scenario: 现有世界的存档格式

- **WHEN** 在超平坦世界里改 y = 0、64、2047，存档
- **THEN** 区域文件里这三处的下标和改动前的编码 `x | z<<4 | y<<8` 相同

### Requirement: 命令按世界高度检查

`setblock`、`fill` 和执行条件的位置检查 SHALL 用当前世界的高度范围。

#### Scenario: 原版世界的边界

- **WHEN** 在原版世界里执行 `setblock 0 -64 0 stone` 和 `setblock 0 -65 0 stone`
- **THEN** 前一条成功，方块变了；后一条失败，报错和现有世界里越界时的一样

#### Scenario: 现有世界的边界

- **WHEN** 在超平坦世界里执行 `setblock 0 -1 0 stone` 和 `setblock 0 2047 0 stone`
- **THEN** 前一条失败，后一条成功
