# mod-payloads Specification

## Purpose

模组注册客户端发给服务端的消息，在客户端那边发出，下一个世界刻交给服务端的处理器。照 NeoForge `PayloadRegistrar.playToServer`、`ClientPacketDistributor.sendToServer`；单进程里不编码、不走网络。

## Requirements

### Requirement: 注册客户端到服务端的消息

照 NeoForge `PayloadRegistrar.playToServer`。模组 SHALL 能在 `init` 里注册一种消息：名字（`<模组 id>:<路径>`，命名空间是注册它的模组）、内容的类型、收到时调用的处理器，并拿到这种消息的句柄。同一个名字注册两次 SHALL 报错并停止启动，报错含这个名字。单进程里消息不编码、不走网络。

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
