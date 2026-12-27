# compat-bridge-players Specification

## Purpose

几个玩家在场时，走兼容桥的 Java 模组看到的玩家对象、菜单、座位各是各的，互相不顶掉；走桥的实体和世界的每刻事件，不管几个人在场，一刻只走一次。

## Requirements

### Requirement: 各是各的玩家对象

几个玩家在场时，每个玩家 SHALL 有自己的 `ServerPlayer` 对象，在场期间一直是同一个（重生时照旧换新的）；处理谁的事，监听、方块回调、网络包拿到的 SHALL 是谁的对象，手上的东西是他的；监听、网络包里读到的位置是他的，读别人的对象得到的 SHALL 是别人的位置（最多晚一刻）。人离开以后他的对象 SHALL 不再用，下一个用同一个编号进来的是新对象。

#### Scenario: 两个人各点一次

- **WHEN** 甲、乙先后右键同一块方块，监听记下玩家对象和他的位置；两个人再各点一次
- **THEN** 甲两次是同一个对象，乙两次是另一个，位置各是各的

#### Scenario: 走了再来

- **WHEN** 乙离开，丙进来，用了乙的编号，右键同一块方块
- **THEN** 监听拿到的不是乙的对象，丙没有坐着、没有开着菜单

### Requirement: 各坐各的

专用服务器和局域网来客 SHALL 都能坐到走桥模组的实体上。一个人坐下、起来 SHALL 不影响别人坐着的。

#### Scenario: 两把椅子

- **WHEN** 甲坐到一把椅子上，乙坐到另一把上，过 5 刻，甲起来，再过 2 刻
- **THEN** 甲起来了，他那把的实体没了，乙还坐着，他那把的实体还在

### Requirement: 各开各的菜单

一个人打开、关上走桥模组的菜单 SHALL 不影响别人开着的：每格的规则、Shift 点击、`stillValid`、`removed` 都 SHALL 用他自己的那个菜单。

#### Scenario: 两个人开着两个柜子

- **WHEN** 甲打开一个柜子，乙打开另一个，甲关上他的
- **THEN** 甲的菜单收到一次 `removed`，乙的没有收到，乙接着 Shift 点击照常搬动

### Requirement: 世界的一刻只走一次

几个玩家在场时，`ServerTickEvent`、`LevelTickEvent` 的 `Pre`、`Post` 和走桥的实体 `tick` SHALL 一个游戏刻只有一次；`PlayerTickEvent` SHALL 每人一次。

#### Scenario: 两个人过三刻

- **WHEN** 两个人在场，场上有一个走桥的实体，世界走 3 刻
- **THEN** 服务端、世界的每刻事件 `Pre`、`Post` 各 3 次，实体 `tick` 3 次，玩家的每刻事件每人 3 次

### Requirement: 发给指定的玩家

`PacketDistributor.sendToPlayer` SHALL 发给给的那个玩家对象对应的人，不管现在在处理谁的事；`sendToPlayersNear` 的除外、`sendToPlayersTrackingEntity` 的不发给自己 SHALL 也按给的那个对象。

#### Scenario: 处理甲时发给乙

- **WHEN** 乙先点过一次方块，监听记下他的对象；甲再点，监听里用 `sendToPlayer` 发给记下的乙
- **THEN** 只有乙的客户端收到
