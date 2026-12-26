# trees Specification

## Purpose

树木模组（`mods/trees`，默认不装，真实地球带着它）：圆枝干的树、分段长大的树苗、会动的花草树叶。不装时树和树苗照原版。

## Requirements

### Requirement: 树苗分段长成圆枝干的树

装了 `trees` 时，树苗 SHALL 先冒出第一段圆枝干，之后每次骨粉或随机刻有机会再长一段，直到长成；树的样子由位置定。没装时照原版长。

#### Scenario: 每种树都能长成、砍断整棵倒

- **WHEN** 装了 `trees`；对橡树、白桦、云杉、丛林木、金合欢、深色橡树、樱花、杜鹃、红树的树苗各用 120 次骨粉
- **THEN** 每种都长出 8 格以上的枝干和 30 片以上的树叶
- **AND** 挖断底下以后（红树除外），枝干和树叶都不剩，有一棵正在倒的树，400 刻内倒下，掉出原木

#### Scenario: 不装时不长枝干

- **WHEN** 没装 `trees`，橡树苗用骨粉长成
- **THEN** 世界里没有圆枝干方块

### Requirement: 默认不装，真实地球带着它

`trees` SHALL 在游戏带着的模组里、默认不装。`real_earth` SHALL 依赖它：只写 `real_earth` 不写 `trees` 时启动报错，说明缺了 `trees`。

#### Scenario: 默认的模组列表

- **WHEN** 不带 `--mods` 启动
- **THEN** 装上的模组里没有 `trees`

#### Scenario: 只写真实地球

- **WHEN** `--mods real_earth`
- **THEN** 启动报错，信息里有 `real_earth` 和 `trees`

### Requirement: 活动画法

`trees` SHALL 打开蓬松壳、摆动和落叶堆三种画法。

#### Scenario: 三种都开

- **WHEN** 装了 `trees`，查花草树叶的画法
- **THEN** 蓬松壳、摆动、落叶堆都是开的
