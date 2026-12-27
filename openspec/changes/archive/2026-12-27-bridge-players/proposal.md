# 走桥的模组认得每个玩家（bridge-players）

## Why

兼容桥的 Java 那边只有一个玩家对象、一个打开的菜单、一个座位。专用服务器和局域网里几个人一起玩时，大家共用这一份：专用服务器上坐不了 Java 模组的椅子，两个人同时坐、同时开柜台会互相顶掉，`sendToPlayer` 也只能发给正在处理的那个人。

## What Changes

- 引擎换人时告诉桥现在是几号玩家；桥每次进 Java 之前换成他的玩家对象、菜单和座位。
- 专用服务器和局域网来客能坐 Java 模组的椅子，各坐各的。
- 走桥的实体、服务端和世界的每刻事件，几个人在场时一刻也只走一次。
- `sendToPlayer`、`sendToPlayersNear` 的除外，按给的那个玩家对象发，不再只认正在处理的人。
- 人走了，他的玩家对象、菜单、座位一起收掉。

不做：一个玩家都不在场时的每刻事件；按范围找玩家（`getEntitiesOfClass(Player.class)`）；在一个人的回调里改另一个玩家，或者读他位置以外的东西（血量、手上的东西）。

## Capabilities

### New Capabilities

- `compat-bridge-players`：几个玩家在场时，走桥的模组看到的玩家、菜单、座位各是各的。

### Modified Capabilities

无：一个人时的规矩（`compat-bridge-seats`、`compat-bridge-menus`、`compat-bridge-events`）不变。

## Impact

`jvmbridge`（`Player`、`Menus`、`Entities`、`Events`、`Payloads`，`src/{seat,event,payload}.rs`）、`sim/src/hooks`（登记桥的接口）、`game/src/{someone,vehicle}.rs`、`client/src/{camera,java_mods}.rs`。没有新依赖，协议和存档不变。
