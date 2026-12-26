# dedicated-server：能跑的专用服务器（连接这一半）

## Why

`crates/server` 现在只有一个空转的 20 TPS 循环。联机验收要一个专用服务器进程带两个客户端进程；世界那一半（`game` 进服务器）等联机甲、乙合回再接，但配置、名单、登录检查、两种线路、保活、状态查询、控制台这些和世界无关，可以先做完，并且先在真线路上跑通。管理命令（`ban`、`op`、`whitelist` 等）也要有名单可改。

## What Changes

- `crates/server` 变成库加程序。库里：
  - `properties`：`server.properties`，读写格式和项的名字照原版 `Settings`、`DedicatedServerProperties`；自己加的项带 `rmc-` 前缀。
  - `lists`：`ops.json`、`whitelist.json`、`banned-players.json`、`banned-ips.json`，文件名和格式照原版 `StoredUserList` 一族。
  - `players`：`PlayerList`，登录检查的次序和原因照原版 `PlayerList.canPlayerLogin`，管理员等级、绕过人数上限、白名单。
  - `dedicated`：`DedicatedServer`，把上面这些接到 `protocol::ServerConnectionListener`：QUIC 和 WebSocket 同时听、离线登录、同名后来者踢掉先来的、保活和超时、空闲超时、加入和离开的广播、聊天转发、关闭时通知玩家。
  - `console`：从标准输入读命令。这个变更里只认 `stop`，其余命令等 `commands-admin`。
- 世界先是空的：玩家进来收到 `login` 包和玩家列表，看不到方块。接世界时只换"进来以后发什么"那一段。
- `protocol` 加状态查询：不登录就能问服务器的说明、人数、版本（服务器列表要用）。原版是握手包里的意图加一个单独的阶段；这里的握手在传输层，所以放在登录阶段开头，多两种上行包、两种下行包。
- 服务器的 QUIC 身份（自签证书）首次启动生成，存在服务器目录，重启不变。

不做：正版验证（`online-mode=true` 时照离线模式跑并在日志里说明）、RCON、GameSpy 查询、管理服务器（`management-server-*`）、资源包、看门狗。

## Capabilities

### New Capabilities

- `dedicated-server`：专用服务器的配置文件、名单文件、登录检查、线路、保活和超时、广播、控制台、关闭。

### Modified Capabilities

- `net-protocol`：加一条需求「状态查询」。

## Impact

- `crates/server`：加依赖 `protocol`、`net`、`world`、`serde_json`（都是工作区里已有的），不加新的外部依赖。
- `crates/protocol`：`packets.rs` 登录阶段多四种包，`server.rs` 多一个钩子 `ServerHooks::status`，新文件 `status.rs`。现有包的包号不变（新包加在表的末尾）。
- 客户端、单人不受影响。
