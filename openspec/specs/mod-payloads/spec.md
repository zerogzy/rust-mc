# mod-payloads Specification

## Purpose

模组登记两个方向的联机消息：照 NeoForge `PayloadRegistrar` 写编解码和处理器，客户端发的在下一个世界刻交给服务端的处理器。单人不编码、不走网络；联机走 `custom_payload`，进服时按版本协商。也能登记成收到就处理、不等下一刻的。枪、轻松建造这些模组的动作走它。

## Requirements

### Requirement: 注册客户端到服务端的消息

照 NeoForge `PayloadRegistrar.playToServer`。模组 SHALL 能在 `init` 里注册一种消息：名字（`<模组 id>:<路径>`，命名空间是注册它的模组）、内容的编解码、收到时调用的处理器，并拿到这种消息的句柄。登记时 SHALL 写明版本，能标成可选。同一个名字注册两次 SHALL 报错并停止启动，报错含这个名字。单进程里消息不编码、不走网络。

#### Scenario: 注册后拿到句柄

- **WHEN** 测试模组 `rmc_test_a` 注册消息 `ping`，内容是一个整数
- **THEN** 启动成功，这种消息的名字是 `rmc_test_a:ping`

#### Scenario: 重名

- **WHEN** 测试模组两次注册路径是 `ping` 的消息
- **THEN** 启动失败，报错里含有 `rmc_test_a:ping`

### Requirement: 发送和送达

照 NeoForge `ClientPacketDistributor.sendToServer`。客户端那边的代码 SHALL 能通过句柄发出一条消息。进了世界以后，发出的消息 SHALL 在下一个世界刻开始时、这一刻的玩家每刻事件之前，按发出的先后各交给处理器一次。处理器拿到消息的内容和事件上下文：上下文里有发消息的玩家（含主手副手的物品），能读世界，能交命令，命令照现有的规则执行。世界不走刻（暂停）时消息留着，恢复后的第一刻送达。退出世界时还没送达的消息 SHALL 丢掉，不带进下一个世界。

#### Scenario: 下一刻送达，在玩家每刻事件之前

- **WHEN** 测试模组注册消息 `ping`，同时订阅玩家每刻事件，两边按调用顺序记下来；两刻之间发出一条内容是 7 的消息；世界推进 1 刻
- **THEN** 记录是：收到消息（内容 7），然后玩家每刻事件；再推进 1 刻，消息不再收到

#### Scenario: 按发出的先后

- **WHEN** 两刻之间依次发出内容是 1、2、3 的三条消息；世界推进 1 刻
- **THEN** 处理器依次收到 1、2、3

#### Scenario: 处理器读得到玩家并能交命令

- **WHEN** 玩家主手拿着苹果；处理器记下上下文里玩家主手的物品，并交出"给玩家 1 个圆石"的命令；发出一条消息，世界推进 1 刻
- **THEN** 处理器记下的是苹果，玩家物品栏里多了 1 个圆石

#### Scenario: 不带进下一个世界

- **WHEN** 发出一条消息后没有走刻就退出世界，再进入另一个世界并推进 1 刻
- **THEN** 处理器收到 0 次

### Requirement: 服务端到客户端的消息

照 NeoForge `PayloadRegistrar.playToClient`、`playBidirectional` 和 `PacketDistributor`。模组 SHALL 能注册服务端发给客户端的、两个方向都能发的消息，并通过句柄发给一个玩家或者全部玩家。客户端 SHALL 按发出的先后交给客户端的处理器。

#### Scenario: 单人收到

- **WHEN** 服务端那边发给本地玩家内容是 1、2 的两条消息，世界推进 1 刻
- **THEN** 客户端的处理器依次收到 1、2，各一次

#### Scenario: 只发给一个人

- **WHEN** 两个玩家连着服务器，服务端给其中一个发一条，再给全部发一条
- **THEN** 那一个收到两条，另一个只收到后一条

### Requirement: 联机时的消息

联机时消息 SHALL 用原版的 `custom_payload` 包送。服务端 SHALL 把收到的消息和同一个玩家的动作按到的先后办，处理器拿到的玩家是发消息的那一个。两端的登记不一样时照 NeoForge 协商：必需的消息缺了或者版本不同 SHALL 断开并说出是哪一种，可选的 SHALL 能连上、那一种不发。内容解不开 SHALL 断开。

#### Scenario: 送到服务端

- **WHEN** 连着专用服务器的两个玩家各发一条消息（QUIC 和 WebSocket 各试一遍）
- **THEN** 服务端的处理器各收到一次，内容相同，处理器看到的玩家是各自的发送者

#### Scenario: 和动作的先后

- **WHEN** 客户端先换到另一格快捷栏，再发消息
- **THEN** 处理器看到玩家手里是换过以后的物品

#### Scenario: 版本不同

- **WHEN** 两端同一种必需消息的版本不同
- **THEN** 客户端进不了游戏，断开的原因里有这种消息的名字

#### Scenario: 可选的没有

- **WHEN** 服务端没有登记客户端的一种可选消息
- **THEN** 能进游戏，客户端发这一种时什么也不发生，不断开

### Requirement: 发给一部分玩家

照 NeoForge `PacketDistributor.sendToPlayersNear`、`sendToPlayersTrackingChunk`。服务端 SHALL 能把一条消息发给离某处不到一段距离的玩家，或者手里有某一列区块的玩家，都能除掉正在处理的那个玩家。正在处理一个玩家的事时（事件、消息）发给"正在处理的玩家"的，SHALL 只送到他那里。

#### Scenario: 离得近的

- **WHEN** 两个玩家连着服务器，一个离某处 5 格，一个离 100 格；服务端发给离那里 32 格以内的
- **THEN** 只有近的那个收到

#### Scenario: 除了自己

- **WHEN** 服务端处理其中一个玩家发来的消息时，发给手里有他脚下那一列的玩家，除掉他；两个人站在一起
- **THEN** 只有另一个收到

### Requirement: 收到就处理的消息

照 NeoForge `PayloadRegistrar.executesOn(HandlerThread.NETWORK)`，模组 SHALL 能把一种消息登记成收到就处理，不等下一个世界刻；处理时 SHALL 能读写世界、物品栏和生物，处理里发出的声音和消息 SHALL 当场送出去。没这么登记的 MUST NOT 改变。

#### Scenario: 两刻之间

- **WHEN** 单人游戏两刻之间发一条这样的消息，处理时挖掉一格、回一条消息
- **THEN** 不走下一刻，那一格就没了，回的消息也到了
