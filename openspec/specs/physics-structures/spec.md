# physics-structures Specification

## Purpose

装上物理结构模组时能动的船：由方块搭成、浮在水上、会撞地形，在单独的物理线程上算；默认不装，不装时没有物理线程，画面和存档也不受影响。

## Requirements

### Requirement: 船由模组提供

方块搭的船 SHALL 由模组 `physics_structures` 提供，默认不装。船 SHALL 按物理落下、停在地形上；掉出世界的 SHALL 拆掉。

#### Scenario: 默认不装

- **WHEN** 按默认的模组列表启动
- **THEN** 没有装 `physics_structures`，列表里有它

#### Scenario: 落到地上

- **WHEN** 在平地上方 6 格放一个 3×3×3 的木板块
- **THEN** 它落到地面停住；取得出 27 个方块，每个区段都有光照页

#### Scenario: 掉出世界

- **WHEN** 在没有地面的世界里放一块，让它一直往下掉
- **THEN** 掉到虚空以下时没有了
