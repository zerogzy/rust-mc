## ADDED Requirements

### Requirement: 远程控制台
`enable-rcon=true` 时服务器 SHALL 在 `rcon.port` 上听 RCON，报对 `rcon.password` 的连接能执行命令，权限和控制台一样，来源的名字是 `Rcon`，反馈回给它。`broadcast-rcon-to-ops` 管这些命令告不告诉管理员、记不记日志。没有密码、端口不对或被占着时 SHALL 警告并不开，服务器照常跑。连接数 SHALL 有上限，一直不报密码的 SHALL 断开。

#### Scenario: 报对密码以后执行命令
- **WHEN** 远程控制台报对密码，发 `list`、`/list`、不认识的命令、不认识的请求、`ban-ip 10.1.2.3`
- **THEN** 回答带着请求的编号，内容和控制台执行的一样；不认识的说明原因；封禁的来源是 `Rcon`

#### Scenario: 密码不对
- **WHEN** 没报密码、报错密码、报对以后又报错，再发命令
- **THEN** 回编号 -1，命令不执行

#### Scenario: 包拆开了或连着到
- **WHEN** 几个请求连着发，中间断成两段到
- **THEN** 按次序一个个回答

#### Scenario: 回答很长
- **WHEN** 命令的反馈超过 4096 个字
- **THEN** 分成几条回，编号一样，接起来是完整的

#### Scenario: 乱发
- **WHEN** 对方发来的长度不对
- **THEN** 断开它，别的连接照常能用

#### Scenario: 告诉管理员
- **WHEN** `broadcast-rcon-to-ops` 开着或关着，远程控制台执行一条会告诉管理员的命令
- **THEN** 开着时在线的管理员收到、日志里有；关着时都没有

#### Scenario: 开不了
- **WHEN** 没写密码、端口是 0 或超出范围、端口被占着
- **THEN** 日志里警告，远程控制台不开，玩家照样能进

#### Scenario: 远程停服务器
- **WHEN** 远程控制台发 `stop`
- **THEN** 先收到回答，再断开，服务器停下

### Requirement: 查询协议
`enable-query=true` 时服务器 SHALL 在 `query.port` 的 UDP 上照 GS4 回答说明、世界名、人数、上限、端口和玩家名单。对方 SHALL 先要到令牌才能问，令牌只对要它的地址有效。端口用不了时 SHALL 警告并不开。

#### Scenario: 问简单的
- **WHEN** 拿着令牌问简单的状态
- **THEN** 收到说明、`SMP`、世界名、人数、上限、端口、地址，次序和写法照原版

#### Scenario: 问全部
- **WHEN** 拿着令牌问全部状态
- **THEN** 收到照原版次序的键值和在线玩家的名字

#### Scenario: 没有令牌
- **WHEN** 没有令牌、令牌不对或用别的地址要来的令牌问
- **THEN** 不回答；之后正常的请求照样回答

#### Scenario: 端口和 QUIC 撞了
- **WHEN** `query.port` 和 `server-port` 一样，QUIC 开着
- **THEN** 日志里警告要换一个端口，查询协议不开，玩家照样能进

### Requirement: 看门狗
服务器程序跑着时，一刻比该开始的时候晚了超过 `max-tick-time` 毫秒，SHALL 写 `crash-reports/crash-<时间>-server.txt`、记日志、以退出码 1 结束程序，不再存世界。不大于 0 时 SHALL 不管。正常关服时的存盘 SHALL 不算。

#### Scenario: 一刻卡住
- **WHEN** 一刻走的时间超过 `max-tick-time`
- **THEN** 程序以退出码 1 结束，有一份报告，写着卡在哪

#### Scenario: 关掉
- **WHEN** `max-tick-time=-1`，执行一条很慢的命令再 `stop`
- **THEN** 程序正常停下，没有报告
