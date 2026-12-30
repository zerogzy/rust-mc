# Spec Delta

## ADDED Requirements

### Requirement: 在哪条线程上处理

照 `PayloadRegistrar.executesOn`、`HandlerThread`。登记成 `MAIN`（默认）的处理器 SHALL 在服务端线程（发往客户端的在客户端线程）上跑；登记成 `NETWORK` 的 SHALL 在名字以 `Netty` 开头的网络线程上跑，同一个玩家发来的按发出的先后，不占服务端线程。

#### Scenario: 登记在网络线程上

- **WHEN** 测试模组登记一种 `executesOn(HandlerThread.NETWORK)` 的包，处理器说出线程名和 `isSameThread()`，再睡 200 毫秒；客户端连发 3 个
- **THEN** 三次说的线程名都以 `Netty` 开头，`isSameThread()` 都是假，先后和发的一样，这 600 毫秒里世界至少走了 8 刻

## MODIFIED Requirements

### Requirement: 收发

单人和联机时包 SHALL 都送到对面的处理器，内容相同，按发出的先后。服务端的处理器 SHALL 在世界的回调里跑，拿得到发包的玩家，能读写世界；`reply` 发回给他。`enqueueWork` 的任务在 `MAIN` 的处理器里 SHALL 当场执行，在 `NETWORK` 的处理器里 SHALL 排到服务端线程（客户端的排到客户端线程）执行，同一个玩家的按交的先后。`PacketDistributor` 的各种收件人照 `mod-payloads`。处理器和任务抛的异常 SHALL 写进日志，游戏照常。

#### Scenario: 发到服务端再回来

- **WHEN** 客户端发 `ping`，内容是一个数、一段中文、一个位置；处理器在那个位置放一块石头，用 `reply` 回一条 `pong`；世界推进两刻
- **THEN** 处理器收到的内容和发的一样，那一格是石头，客户端的处理器收到 `pong` 一次

#### Scenario: 处理事件时发给玩家

- **WHEN** 玩家右键一块方块，监听里用 `sendToPlayer` 发给他一条
- **THEN** 他的客户端处理器收到一次

#### Scenario: 处理器抛异常

- **WHEN** 处理器收到第一条时抛异常，接着又来一条
- **THEN** 日志里有一条错误写着这种包的名字，第二条照常处理

#### Scenario: 网络线程上交任务

- **WHEN** `NETWORK` 的处理器用 `enqueueWork` 在包里写的位置放一块石头，任务完了再用 `thenRun` 说 `done`
- **THEN** 任务里 `isSameThread()` 是真，两刻以后那一格是石头，`done` 说了一次
