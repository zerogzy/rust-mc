## MODIFIED Requirements

### Requirement: 注册客户端到服务端的消息

照 NeoForge `PayloadRegistrar.playToServer`。模组 SHALL 能在 `init` 里注册一种消息：名字（`<模组 id>:<路径>`，命名空间是注册它的模组）、内容的编解码、收到时调用的处理器，并拿到这种消息的句柄。登记时 SHALL 写明版本，能标成可选。同一个名字注册两次 SHALL 报错并停止启动，报错含这个名字。单进程里消息不编码、不走网络。

#### Scenario: 注册后拿到句柄

- **WHEN** 测试模组 `rmc_test_a` 注册消息 `ping`，内容是一个整数
- **THEN** 启动成功，这种消息的名字是 `rmc_test_a:ping`

#### Scenario: 重名

- **WHEN** 测试模组两次注册路径是 `ping` 的消息
- **THEN** 启动失败，报错里含有 `rmc_test_a:ping`

## ADDED Requirements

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

### Requirement: 枪的动作走消息

联机时开火、装弹、换模式、换瞄准镜、扔手雷、收放饰品栏的枪、瞄准 SHALL 用消息 `pointblank:gun_act` 告诉服务端，由服务端结算；开火 SHALL 带着画面上显示的是第几刻。不是有限数的坐标、方向太多的 SHALL 断开。

#### Scenario: 联机开火

- **WHEN** 连着服务器的玩家拿着装了弹的枪朝一只牛开火
- **THEN** 服务端的牛掉血，枪里少一发；服务端拿到的画面时刻和客户端发的相同

#### Scenario: 联机装弹和换模式

- **WHEN** 连着服务器的玩家装弹、换一次开火模式
- **THEN** 服务端背包里的子弹变少、枪里变多，开火模式换到下一个

#### Scenario: 联机扔手雷

- **WHEN** 连着服务器的玩家扔出手雷
- **THEN** 服务端飞着一颗手雷，手里少一个
