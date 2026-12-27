# net-display Specification

## Purpose

规定命令做出来的画面（展示实体、后处理效果）和闪电照亮天空怎样同步给联机的玩家，画面只读收到的那一份；单人的服务端在自己的线程上时走同一条路。

## Requirements

### Requirement: 展示实体同步
`text_display`、`item_display`、`block_display` 和 `interaction` SHALL 用实体包发给看得到的玩家，数据变了 SHALL 重发，删掉 SHALL 通知。`marker` SHALL NOT 发。

#### Scenario: 召唤和改
- **WHEN** 联机的玩家身边 `/summon text_display ~ ~ ~ {text:"hi"}`，再用 `/data merge` 把字改成 `yo`
- **THEN** 他的副本里先有一个写着 `hi` 的展示实体，之后写着 `yo`，位置和服务端一样

#### Scenario: 删掉
- **WHEN** `/kill` 掉这个展示实体
- **THEN** 他的副本里没有它了

#### Scenario: 标记不发
- **WHEN** 在他身边 `/summon marker`
- **THEN** 他没有收到这个实体

#### Scenario: 骑着走
- **WHEN** 展示实体骑在一只走动的生物上
- **THEN** 他的副本里它每刻的位置和滑过的距离都和服务端一样；`/tp` 挪它时当场到，不滑过去

### Requirement: 后处理效果同步
玩家身上的后处理效果 SHALL 在变了的时候按次序整份发给他，进来时有的 SHALL 发一次。

#### Scenario: 加上和清掉
- **WHEN** 对他执行 `/posteffect` 加上 `minecraft:invert`，再清掉
- **THEN** 他的副本里先有这一个，之后没有

### Requirement: 闪电照亮天空
客户端 SHALL 在收到的闪电亮着时自己照亮天空，照 26.3 `LightningBolt.tick` 两刻后暗下来。

#### Scenario: 亮一下
- **WHEN** 玩家身边落下一道闪电
- **THEN** 他的副本里天空照亮的计数每刻都和服务端一样，闪电没了以后两刻内归零
