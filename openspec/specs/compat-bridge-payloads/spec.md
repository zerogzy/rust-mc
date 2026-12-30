# compat-bridge-payloads Specification

## Purpose

走兼容桥的 Java 模组登记、发出、处理网络包：接上引擎的模组消息，单人和联机都送得到，写出的字节照原版。

## Requirements

### Requirement: 登记网络包

照 NeoForge `RegisterPayloadHandlersEvent`、`PayloadRegistrar`。走桥的模组登记的 `playTo*`、`common*` 包 SHALL 进引擎的消息表，名字是它的 `Type.id()`，版本、可选、方向照登记的。名字的命名空间是 `minecraft`、版本是空的、名字重复、发往服务端却没有处理器的，SHALL 照 NeoForge 抛异常，别的包和模组照常。登记完以后 SHALL 触发 `RegisterClientPayloadHandlersEvent`。

#### Scenario: 登记的都在表里

- **WHEN** 测试模组登记发往服务端的 `rmc_test_payloads:ping`（版本 `1`）、可选的发往客户端的 `rmc_test_payloads:pong`（版本 `2`）、两个方向的 `other_space:both`
- **THEN** 引擎的消息表里有这三种，方向、版本、可不可选都和登记的一样

#### Scenario: 登记错的

- **WHEN** 测试模组登记命名空间是 `minecraft` 的包、空版本的包、重名的包、没有处理器的发往服务端的包
- **THEN** 四次都抛异常，消息表里没有它们，前面登记过的还在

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

### Requirement: 包的内容

`StreamCodec`、`ByteBufCodecs`、`FriendlyByteBuf` 写出的字节 SHALL 和原版 26.3 一样，读回来和写的相同；物品和注册表里的东西除外：按名字写，物品叠只带种类、数量、磨损。联机时收到的内容解不开、或者解完还有剩的字节，SHALL 断开连接，不交给处理器。

#### Scenario: 字节和原版一样

- **WHEN** 用 `ByteBufCodecs.VAR_INT` 写 300、`STRING_UTF8` 写 `é`、`BlockPos.STREAM_CODEC` 写 (1, 2, 3)
- **THEN** 字节依次是 `AC 02`、`02 C3 A9`、`00 00 00 40 00 00 30 02`

#### Scenario: 都读得回来

- **WHEN** 把 `ByteBufCodecs` 的各种数、列表、表、可选值、两者之一，和位置、名字、方向、UUID、物品叠写进去再读
- **THEN** 读出来的都和写的相同

#### Scenario: 解不开

- **WHEN** 引擎用 `ping` 的解码去解少了一半的字节，和后面多一个字节的
- **THEN** 两次都是错误，处理器没有被调

### Requirement: 在哪条线程上处理

照 `PayloadRegistrar.executesOn`、`HandlerThread`。登记成 `MAIN`（默认）的处理器 SHALL 在服务端线程（发往客户端的在客户端线程）上跑；登记成 `NETWORK` 的 SHALL 在名字以 `Netty` 开头的网络线程上跑，同一个玩家发来的按发出的先后，不占服务端线程。

#### Scenario: 登记在网络线程上

- **WHEN** 测试模组登记一种 `executesOn(HandlerThread.NETWORK)` 的包，处理器说出线程名和 `isSameThread()`，再睡 200 毫秒；客户端连发 3 个
- **THEN** 三次说的线程名都以 `Netty` 开头，`isSameThread()` 都是假，先后和发的一样，这 600 毫秒里世界至少走了 8 刻
