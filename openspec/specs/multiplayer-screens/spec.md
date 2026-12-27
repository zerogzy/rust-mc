# multiplayer-screens Specification

## Purpose

客户端的多人游戏界面：服务器列表怎么存、怎么查状态，怎么加入和直接连接一个服务器，连接中、断开时玩家看到什么。照原版 26.3 的 `JoinMultiplayerScreen`、`ConnectScreen`、`DisconnectedScreen`，传输换成本项目的 QUIC 和 WebSocket。

## Requirements

### Requirement: 服务器列表

客户端 SHALL 把服务器列表存在 `run/servers.json`，能添加、编辑、删除、上下移动。直接连接过而不在列表里的地址 SHALL 存成隐藏条目，最多 16 个，新的在前。文件读不出来时 SHALL 当成空列表，并把坏文件改名留着。

#### Scenario: 重开还在
- **WHEN** 添加两个服务器，把第二个上移，重新读文件
- **THEN** 次序、名字、地址都和改过的一样

#### Scenario: 隐藏条目有上限
- **WHEN** 依次直接连接 17 个不在列表里的地址
- **THEN** 隐藏条目有 16 个，最早的那个没有了，列表页上一个都不显示

#### Scenario: 添加隐藏过的地址
- **WHEN** 添加一个已经是隐藏条目的地址
- **THEN** 它变成显示的，隐藏条目里不再有它

#### Scenario: 文件坏了
- **WHEN** `servers.json` 不是合法的 JSON
- **THEN** 列表是空的，坏文件改名留在旁边，之后能正常保存

### Requirement: 服务器状态

列表页 SHALL 查询每个服务器的状态，显示说明、在线人数和延迟。查询 SHALL 不卡住画面，最多 5 个同时进行。

#### Scenario: 查到了
- **WHEN** 列表里有一个开着的服务器
- **THEN** 这一条显示它的说明和人数，状态是连得上

#### Scenario: 连不上
- **WHEN** 列表里的地址没有服务器
- **THEN** 这一条显示连不上，别的条目照常查到

#### Scenario: 版本不同
- **WHEN** 服务器的协议版本和客户端不一样
- **THEN** 这一条显示服务器的版本，状态是不兼容

#### Scenario: 关掉列表页
- **WHEN** 查询没做完就关掉列表页
- **THEN** 查询作废，之后的结果不改列表

### Requirement: 连接服务器

加入服务器 SHALL 打开连接页，显示进行到哪一步，能取消。地址没写协议时 SHALL 先试 QUIC 再试 WebSocket。失败和断开 SHALL 显示原因。

#### Scenario: 走完登录
- **WHEN** 加入一个开着的服务器
- **THEN** 连接页走到加载地形，随后进到服务器的世界里，服务器的在线名单里有这个玩家

#### Scenario: 只开了 WebSocket
- **WHEN** 地址没写协议，服务器只听 WebSocket
- **THEN** 换到 WebSocket 连上

#### Scenario: 取消
- **WHEN** 连接过程中按取消
- **THEN** 回到列表页，服务器那边没有留下这个玩家

#### Scenario: 被拒绝
- **WHEN** 服务器开着白名单，玩家不在名单里
- **THEN** 断开页显示服务器给的原因

#### Scenario: 服务器关闭
- **WHEN** 连上以后服务器关闭
- **THEN** 断开页显示服务器关闭的原因

#### Scenario: 证书变了
- **WHEN** 连过的服务器换了证书再连
- **THEN** 不连，断开页写出新旧两个指纹；按「忘掉旧指纹」以后再连能连上

### Requirement: 局域网里的世界

服务器列表打开时 SHALL 听局域网广播，把收到的世界列在自己存的服务器后面，照原版显示标题、说明和地址；它们 SHALL 只能加入，不能编辑、删除、移动，也不存盘。

#### Scenario: 列出来
- **WHEN** 列表页开着，收到同一个世界的两次广播
- **THEN** 列表里多一行，不是两行

#### Scenario: 加入
- **WHEN** 选中局域网的世界，点加入
- **THEN** 照广播来的地址和端口连上

#### Scenario: 不能改
- **WHEN** 选中局域网的世界
- **THEN** 编辑和删除是灰的，按 Shift 加方向键不移动它

#### Scenario: 关掉列表页
- **WHEN** 关掉列表页再打开
- **THEN** 停止听广播，原来的几行没有了，重新收到才出现

#### Scenario: 有人乱发
- **WHEN** 收到 200 个不同地址的广播
- **THEN** 最多列 64 个
