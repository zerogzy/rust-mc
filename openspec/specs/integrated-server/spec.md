# integrated-server Specification

## Purpose

规定单人的服务端在自己的线程上怎样启动、走刻、暂停、存盘和关闭，和客户端怎样来往。用启动参数 `--server-thread` 打开。

## Requirements

### Requirement: 世界在自己的线程上走
`IntegratedServer` SHALL 在自己的线程上开世界、走刻，刻长照世界的刻速。本地玩家 SHALL 经内存连接进来。客户端不出帧时世界 SHALL 照走。

#### Scenario: 不出帧也走
- **WHEN** 开好世界，本地玩家进来以后客户端 1 秒不收包
- **THEN** 世界走了 15 到 25 刻

#### Scenario: 客户端不等世界
- **WHEN** 服务端的一刻要算 200 毫秒，客户端这时收一次包
- **THEN** 收包在 20 毫秒以内返回

#### Scenario: 刻速
- **WHEN** 执行 `tick rate 100`，过 1 秒
- **THEN** 世界走了 75 到 125 刻

#### Scenario: 冲刺完了说结果
- **WHEN** 冲刺 200 刻走完
- **THEN** 本地玩家的聊天栏收到一次 `commands.tick.sprint.report`

#### Scenario: 开不了
- **WHEN** 要开的存档读不了
- **THEN** 返回原因，没有留下线程

### Requirement: 两刻之间办包
两刻之间到的包 SHALL 当场办、当场把改动发回去，不等下一刻。

#### Scenario: 点格子
- **WHEN** 刻速是 1（一刻 1 秒），刚走完一刻，客户端点箱子里的一格
- **THEN** 200 毫秒以内副本里这一格变了

### Requirement: 暂停
客户端要求暂停时服务端 SHALL 停刻，从走变成停时 SHALL 存一次盘；停着时包照样收。对局域网开放着的时候 SHALL NOT 停。

#### Scenario: 停住再接着走
- **WHEN** 要求暂停，过半秒，再接着走
- **THEN** 停着的半秒里世界时间不变，接着走以后时间往前走，没有补跑停着的那些刻

#### Scenario: 停的时候存盘
- **WHEN** 放下一块石头，要求暂停
- **THEN** 不关世界，从磁盘上另读一次存档，石头在

#### Scenario: 开放着
- **WHEN** 世界对局域网开放着，客户端要求暂停
- **THEN** 世界照走

### Requirement: 关闭时先存完
关闭 SHALL 依次断开来客、存盘、结束线程，返回时三样都做完了。句柄没有关就丢掉时 SHALL 照样存盘。

#### Scenario: 关了再开
- **WHEN** 玩家走开几步、放下一块石头、背包里多一样东西，关闭，再开同一个存档
- **THEN** 位置、石头、背包和关的时候一样

#### Scenario: 有来客
- **WHEN** 有局域网来客时关闭
- **THEN** 来客看到「服务器已关闭」，他的存档写好了，端口放掉

### Requirement: 服务端出错不带走客户端
服务端线程出错时，客户端 SHALL 收到断开和原因，SHALL NOT 跟着退出；这时 SHALL NOT 再存盘。

#### Scenario: 一刻里 panic
- **WHEN** 模组的处理器在一刻里 panic 到线程边界
- **THEN** 客户端的连接断开，原因里有那句话；磁盘上的存档还是上一次存的，读得了

### Requirement: 单人的光照和远景
本地玩家 SHALL 直接得到服务端算好的光照和远景的地表变化，光照 SHALL NOT 另算一遍。

#### Scenario: 同一份光照
- **WHEN** 世界加载完
- **THEN** 客户端手里玩家脚下那一列的光照和服务端的是同一个 `Arc`

#### Scenario: 远处看得到改动
- **WHEN** 地面上堆起一根 20 格高的石柱
- **THEN** 客户端收到这一格的新地表高度

### Requirement: 模组的消息
模组在客户端发给服务端的消息 SHALL 在服务端的线程上处理，服务端发给本地玩家的 SHALL 交回客户端的线程处理；同进程 SHALL NOT 编码。

#### Scenario: 两个方向
- **WHEN** 客户端发一条、服务端发一条
- **THEN** 各自在对面的线程上收到，内容一样

### Requirement: 平常的一帧不进服务端线程
在服务端线程上跑一段、等它结果的入口 SHALL 只给测试视图、摆场景、试玩，和玩家按下鼠标键盘时世界选项页问现值用；平常的一帧 SHALL NOT 等服务端。

#### Scenario: 源码里没有
- **WHEN** 扫一遍客户端源码里调这个入口的地方
- **THEN** 只有名单里写明的几个文件
