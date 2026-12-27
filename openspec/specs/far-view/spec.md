# far-view Specification

## Purpose

远景（渲染距离以外只画外形的地形）是引擎自己的能力，不是原版的。这里规定它的开关，以及关着时哪些要照原版。

## Requirements

### Requirement: 远景默认关

设置 SHALL 有远景的开关，默认关；远景画多远是另一项，开关关着时 SHALL 不能改。没有存过开关的旧设置 SHALL 算没开，存过的级数留着。命令行 `--lod N` SHALL 盖过设置。

#### Scenario: 默认设置

- **WHEN** 没有 `options.json`
- **THEN** 远景是关的，渲染距离是 12 个区块

#### Scenario: 旧设置

- **WHEN** `options.json` 里 `far_levels` 是 5，没有开关那一项
- **THEN** 远景是关的；打开以后是 5 级

#### Scenario: 命令行

- **WHEN** 设置里没开，带 `--lod 3` 启动
- **THEN** 这一次有 3 级远景，设置没有变

### Requirement: 关着时照原版

远景关着时 SHALL 没有任何远景的地形，也不在后台算。原版光照和原版天空的雾 SHALL 按渲染距离算，和原版 `FogRenderer`、`AtmosphericFogEnvironment` 一样，不管"雾的距离"选的是哪一项。

#### Scenario: 雾的距离

- **WHEN** 渲染距离 16 个区块，远景关着，"雾的距离"选"超视距"
- **THEN** 渲染距离雾从 230.4 格到 256 格，环境雾的起止就是维度属性给的数

#### Scenario: 远景开着的雾

- **WHEN** 渲染距离 16 个区块，远景 7 级，"雾的距离"选"超视距"
- **THEN** 雾的距离和这个变更之前相同

### Requirement: 当场开关

世界开着时改开关 SHALL 马上生效，不用重进。

#### Scenario: 关掉再打开

- **WHEN** 远景填满以后关掉，再打开
- **THEN** 关掉以后渲染端手里没有远景的网格，也没有在途的任务；再打开以后填满，和一开始就开着的一样
