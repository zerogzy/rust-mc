# vanilla-saplings Specification

## Purpose

不装树木模组时树苗怎么长：照原版 26.3 用同一套树的数据长成树；没有原版 jar 时读不到这些数据，树苗不长。

## Requirements

### Requirement: 树苗照原版长成树

照 26.3 `TreeGrower.growTree`。树苗到了第二阶段再长时，SHALL 一次长成原版数据包里的树：先看有没有凑成 2×2，凑成了用 2×2 的那张表，拿掉四棵树苗；没凑成用普通的表，5×3×5 格里有花时用带蜂巢的那张（有的话）。摆不成时树苗 SHALL 放回原处。

#### Scenario: 单棵橡树苗

- **WHEN** 草地上一棵橡树苗，反复用骨粉直到长成
- **THEN** 树苗那一格是 `oak_log`，周围有 `oak_leaves`，世界里没有圆枝干方块

#### Scenario: 2×2 云杉

- **WHEN** 草地上 2×2 四棵云杉树苗，对其中一棵反复用骨粉直到长成
- **THEN** 四格都是 `spruce_log`

#### Scenario: 单棵深色橡树苗

- **WHEN** 草地上只有一棵深色橡树苗，用骨粉
- **THEN** 骨粉用不上，树苗还在

#### Scenario: 头顶被挡住

- **WHEN** 橡树苗正上方第 2 格是石头，用 40 次骨粉
- **THEN** 树苗还在原处，石头也在

#### Scenario: 超平坦也能长

- **WHEN** 世界是超平坦（生成器没有原版地物），草地上一棵白桦树苗，反复用骨粉直到长成
- **THEN** 树苗那一格是 `birch_log`

### Requirement: 没有原版 jar 时树苗不长

读不到原版数据包时，树苗 SHALL 留在原处，日志 SHALL 有一条警告，不崩溃。

#### Scenario: 没有 jar

- **WHEN** 找不到原版 jar，对橡树苗用骨粉直到该长成
- **THEN** 树苗还在，日志里有一条警告
