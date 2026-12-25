# compat-bridge-seats Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 里只用来坐的实体（椅子、沙发的座位）：玩家怎么坐上去、实体每刻和什么时候消失、怎么起来、实体出错时怎么处理。

## Requirements

### Requirement: 坐到 Java 的实体上

模组的 `Entity` 子类 SHALL 能登记类型、加进世界、按类和范围找到。玩家 `startRiding` 它时 SHALL 坐在它的位置上：玩家的脚在实体位置下面 0.6 格。`LivingEntity` 的子类 SHALL 加不进去，写一条警告。

#### Scenario: 坐下

- **WHEN** 玩家右键 (0, 64, 0) 的 `stool`，它在 (0.5, 64.7, 0.5) 加一个座位实体并让玩家骑上去
- **THEN** 玩家坐在这个实体上，坐的位置是 (0.5, 64.7, 0.5)

#### Scenario: 已经有人坐的不再加

- **WHEN** `stool` 先用 `getEntitiesOfClass` 找这一格里的座位实体，找到就什么都不做；玩家坐着时再右键它
- **THEN** 座位实体还是一个，右键的结果是成功

### Requirement: 每刻和消失

加进世界的 Java 实体 SHALL 每刻 `tick` 一次；一个都没有时 SHALL 不进 JVM。实体 `remove` 以后 SHALL 找不到它，坐着的玩家起来。玩家起来以后，实体的 `getPassengers` SHALL 是空的。换世界时 SHALL 全部清掉。

#### Scenario: 起来以后消失

- **WHEN** 座位实体每刻看没有乘客就移除自己，玩家坐着，过 5 刻，然后起来，再走 1 刻
- **THEN** 前 5 刻实体一直在，起来以后没有了

#### Scenario: 方块没了

- **WHEN** 玩家坐着，`stool` 那一格换成空气，座位实体每刻看那一格是空气就移除自己
- **THEN** 下一刻实体没有了，玩家不再坐着

#### Scenario: 没有实体不进 JVM

- **WHEN** 没有座位实体，世界走 10 刻
- **THEN** 进 JVM 的次数没有因为实体增加

### Requirement: 起来

坐在 Java 实体上的玩家按潜行 SHALL 起来，站在实体的位置上（照 `getDismountLocationForPassenger`）。实体不在了 SHALL 也起来。换到别的座位、骑别的、睡觉、死亡、传送时 SHALL 告诉原来的实体乘客走了，只告诉一次。

#### Scenario: 潜行起来

- **WHEN** 玩家坐在 (0.5, 64.7, 0.5) 的实体上，按潜行
- **THEN** 玩家不再坐着，脚在 (0.5, 64.7, 0.5)，实体收到一次"乘客走了"

#### Scenario: 换了座位

- **WHEN** 玩家坐在实体 1 上，又坐到实体 2 上
- **THEN** 实体 1 收到一次"乘客走了"，实体 2 没有收到

### Requirement: 实体出错

实体的 `tick` 抛异常 SHALL 写一条含实体类型 id 和异常类名的错误，并移除这个实体。

#### Scenario: tick 抛异常

- **WHEN** 座位实体的 `tick` 抛 `IllegalStateException`，走 3 刻
- **THEN** 日志里只有一条含实体类型 id 的错误，实体没有了
