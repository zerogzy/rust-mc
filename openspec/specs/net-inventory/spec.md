# net-inventory Specification

## Purpose

规定玩家的背包和开着的容器怎样由服务端比出变化发给各人，点击这类操作怎样由服务端检查和结算，客户端怎样只照收到的包更新自己那一份。

## Requirements

### Requirement: 背包经包同步
玩家的背包、护甲、副手、饰品栏、鼠标上拿着的和选中的快捷栏格子变了，服务端 SHALL 在这一刻发给他，没变的 SHALL 不发。客户端 SHALL 只照收到的包更新副本；连着别人的服务器时快捷栏、手上的东西和界面 SHALL 显示副本的内容，单人时副本 SHALL 和 `Game` 每一刻相同，弹跳除外。拾取时图标的弹跳 SHALL 由客户端照 26.3 `handleContainerSetSlot` 算：只有没开着别的容器时才弹。

#### Scenario: 捡起东西
- **WHEN** 玩家捡起 3 个石头，进了快捷栏第 0 格
- **THEN** 只发这一格；走完这一刻副本的背包和服务端逐格相同，这一格的图标弹一下

#### Scenario: 没有变
- **WHEN** 玩家站着不动走 100 刻
- **THEN** 不发背包和容器的包

#### Scenario: 开着箱子时护甲变了
- **WHEN** 开着箱子，穿着的胸甲坏掉
- **THEN** 发 `set_player_inventory`，副本的胸甲格是空的

#### Scenario: 死亡和重生
- **WHEN** 背包里有东西的玩家死了再重生，规则 `keep_inventory` 关着
- **THEN** 副本的背包、护甲、副手都是空的

#### Scenario: 写进影子
- **WHEN** 连着服务器，副本收到背包和一个开着的箱子，写进界面读的那一份
- **THEN** 那一份的背包、鼠标上的、箱子每一格和服务端相同；界面重算格子以后仍然相同

### Requirement: 开着的容器经包同步
打开容器时服务端 SHALL 先发打开、再发整份内容和数值，之后只发变了的格子和数值，照 26.3 `AbstractContainerMenu.broadcastChanges`。服务端关掉容器 SHALL 发 `container_close`。编号和客户端开着的对不上的内容 SHALL 丢掉。格子的编号两边 SHALL 相同。

#### Scenario: 打开箱子
- **WHEN** 打开装着东西的箱子
- **THEN** 依次收到打开、内容；副本 63 个格子和服务端逐格相同，标题是箱子的

#### Scenario: 别人往里放
- **WHEN** 甲、乙开着同一个箱子，甲放进 1 个石头
- **THEN** 这一刻乙只收到这一格，甲、乙的副本里这一格相同

#### Scenario: 熔炉在烧
- **WHEN** 开着熔炉烧铁矿，走 200 刻
- **THEN** 每一刻副本的火焰、箭头和服务端相同，烧好的铁锭出现在结果格

#### Scenario: 容器没了
- **WHEN** 开着的箱子被别人挖掉
- **THEN** 收到 `container_close`，界面关上

#### Scenario: 迟到的包
- **WHEN** 关掉 3 号容器以后收到 3 号的内容
- **THEN** 副本不变

### Requirement: 点击由服务端结算
界面里的点击、按钮、改名、停用格子、配方书、创造模式放物品，和换快捷栏格子、中键取物、丢东西、换副手 SHALL 经原版的上行包发给服务端，由它照 26.3 检查、结算，结果发回来。单人 SHALL 在同一帧里看到结果。

#### Scenario: 当场看得到
- **WHEN** 单人开着箱子，左键点有 64 个石头的格子
- **THEN** 发出动作的那次调用返回时，副本里这一格空了，鼠标上是 64 个石头

#### Scenario: 编号对不上
- **WHEN** 服务端开着 5 号容器，收到 4 号的点击
- **THEN** 什么也不变，不断开

#### Scenario: 格子越界
- **WHEN** 63 个格子的箱子收到第 63 格的点击
- **THEN** 什么也不变，不断开

#### Scenario: 状态编号旧了
- **WHEN** 收到的 `state_id` 不是最近发出去的
- **THEN** 点击照样结算，之后整份内容重发一次

#### Scenario: 旁观和死了
- **WHEN** 旁观的玩家发来点击
- **THEN** 格子不变，整份内容重发一次

#### Scenario: 不是创造模式
- **WHEN** 生存模式的玩家发来 `set_creative_mode_slot`
- **THEN** 背包不变

#### Scenario: 放得太多
- **WHEN** 创造模式的玩家发来 65 个石头的 `set_creative_mode_slot`
- **THEN** 背包不变

#### Scenario: 够不着
- **WHEN** 玩家对 20 格外的方块发 `pick_item_from_block`
- **THEN** 背包不变

#### Scenario: 几个人各点各的
- **WHEN** 甲、乙各开着自己的箱子，同一刻里各点一下
- **THEN** 两人的背包、箱子各变各的
