# server-limits Specification

## Purpose

专用服务器防捣乱、防滥用的限制：出生点附近只有管理员能动，浮空太久、发包太快、刷屏的踢出，同一个地址的连接数有上限。规则和默认值照原版 26.3，只有每个地址的连接数是本项目加的，默认不限。单人和局域网世界不受这些限制。

## Requirements

### Requirement: 出生点保护
专用服务器 SHALL 不让不是管理员的人动出生点附近的方块和挂着的东西：x、z 两个方向的距离都不超过 `spawn-protection` 的算附近。一个管理员也没有，或者设成 0 时 MUST NOT 保护。单人和局域网 MUST NOT 保护。

#### Scenario: 普通玩家挖出生点
- **WHEN** 服务器有管理员，`spawn-protection=16`，普通玩家在离出生点 16 格处挖一格
- **THEN** 方块还在，他的客户端也换回原样；17 格处能挖

#### Scenario: 普通玩家在出生点放方块
- **WHEN** 普通玩家在保护范围里对着地面放方块，再倒一桶水
- **THEN** 都没有放下，物品不少；放方块时他收到出生点受保护的提示

#### Scenario: 管理员不受限
- **WHEN** 管理员在同一处挖
- **THEN** 挖得掉

#### Scenario: 没有管理员
- **WHEN** 管理员名单是空的
- **THEN** 谁都能动

### Requirement: 浮空太久踢出
`allow-flight=false` 时，专用服务器 SHALL 踢出没有许可而浮在空中超过原版刻数（平常重力 80 刻）的人，原因是 `multiplayer.disconnect.flying`；骑着东西时按坐骑算。一直往下掉的 SHALL 也算，同原版。创造、旁观、滑翔、水里、梯子上的 MUST NOT 踢。

#### Scenario: 浮在空中
- **WHEN** 生存模式的客户端一直报自己停在空中
- **THEN** 过了 80 刻他被踢出

#### Scenario: 正常玩
- **WHEN** 玩家爬梯子、游泳、在蜘蛛网里慢慢掉、用鞘翅滑翔，各超过 100 刻
- **THEN** 都没有被踢

#### Scenario: 准许飞行
- **WHEN** `allow-flight=true`，客户端一直停在空中
- **THEN** 没有因为浮空被踢

#### Scenario: 传送以后重新数
- **WHEN** 停在空中快满 80 刻的人被命令传送到空中的别处，或者传送到原地
- **THEN** 刻数从头数，再停过 80 刻才踢

### Requirement: 发包太快踢出
`rate-limit` 大于 0 时，专用服务器 SHALL 踢出平均每秒发的包超过它的人，原因是 `disconnect.exceeded_packet_rate`。0 是不限。

#### Scenario: 超过上限
- **WHEN** `rate-limit=100`，一个客户端每秒发 1000 个包
- **THEN** 几秒内被踢出，别的玩家照常玩

### Requirement: 刷屏限制
专用服务器 SHALL 照原版给聊天和命令各记一个数：每条加 20，每刻减 1，到了 20 乘阈值秒数就踢出，原因是 `disconnect.spam`；阈值是 `chat-spam-threshold-seconds` 和 `command-spam-threshold-seconds`，默认 10，0 是不限。管理员 MUST NOT 踢。

#### Scenario: 刷屏
- **WHEN** 普通玩家在一刻里连发 10 句话
- **THEN** 他被踢出

#### Scenario: 正常说话
- **WHEN** 普通玩家每秒说一句，说 30 秒
- **THEN** 没有被踢

#### Scenario: 管理员连发
- **WHEN** 管理员在一刻里连发 20 条命令
- **THEN** 都执行了，没有被踢

### Requirement: 每个地址的连接数
`rmc-max-connections-per-ip` 大于 0 时，专用服务器 SHALL 拒绝同一个地址超过这个数的连接，断开一条后 SHALL 又能进一条；默认 0 是不限。隔着受信的代理时 SHALL 按真地址算。

#### Scenario: 第三条连接
- **WHEN** 上限是 2，同一个地址连第三条
- **THEN** 第三条被拒绝，前两条照常；断开一条以后能再连上
