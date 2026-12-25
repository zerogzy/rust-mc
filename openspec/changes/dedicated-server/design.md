# Design

## D1 模块和接口

`crates/server/src/`：

```rust
// lib.rs
pub mod console; pub mod dedicated; pub mod lists; pub mod players; pub mod properties;
pub use dedicated::{DedicatedServer, StartError, Tuning};

// dedicated.rs
pub struct Tuning {                       // 测试要调的；程序里用默认值
    pub timeouts: protocol::Timeouts,     // 登录、保活、读超时
    pub tick: Duration,                   // 50 毫秒
    pub idle_timeout: Option<Duration>,   // None＝照配置文件的 player-idle-timeout（分钟）
    pub log: bool,                        // 往标准输出写日志
}
impl DedicatedServer {
    /// 读（没有就生成）`dir` 下的 server.properties、四个名单文件、身份证书，开始监听。
    pub fn start(dir: &Path, tuning: Tuning) -> Result<DedicatedServer, StartError>;
    pub fn tick(&mut self);               // 一刻：连接、包、保活、超时、排着的控制台命令
    pub fn run(&mut self, console: Option<console::Console>) -> i32;  // 按 tuning.tick 的节奏跑到停，返回退出码
    pub fn running(&self) -> bool;
    pub fn halt(&mut self);               // 照 MinecraftServer.halt：下一刻收尾
    pub fn quic_addr(&self) -> Option<SocketAddr>;
    pub fn ws_addr(&self) -> Option<SocketAddr>;
    pub fn fingerprint(&self) -> String;  // QUIC 证书的指纹
    pub fn properties(&self) -> &properties::DedicatedServerProperties;
    pub fn player_list(&self) -> &players::PlayerList;
    pub fn player_list_mut(&mut self) -> &mut players::PlayerList;
    pub fn online(&self) -> Vec<protocol::GameProfile>;      // 在游戏里的人，按进来的先后
    pub fn kick(&mut self, id: protocol::Uuid, reason: protocol::Component) -> bool;
    pub fn broadcast(&mut self, message: protocol::Component);          // 系统消息发给所有人
    pub fn execute_console(&mut self, line: &str) -> Vec<String>;      // 执行一行，返回输出的行
    pub fn log_lines(&mut self) -> Vec<String>;                         // 取走积着的日志（测试看）
}
```

`players::PlayerList` 不碰网络：名单、检查、谁在线由 `DedicatedServer` 告诉它。管理命令以后改的就是它。

## D2 配置文件

格式照 `java.util.Properties`（`Settings.loadFromFile`、`store`）：`key=value`，`#`、`!` 开头是注释，`\` 转义（`\n`、`\t`、`\uXXXX`、`\:`、`\=`、`\\`、行尾续行），键和值两边的空白照 Java 的规则。写出时第一行 `#Minecraft server properties`，第二行日期注释，键按字典序（原版用 `SortedProperties`）。

行为照 `Settings`：缺的项补上默认值后**写回文件**；值解析不了（数字、布尔、枚举）用默认值并记一行日志；不认识的键原样保留。

读哪些项：`server-ip`、`server-port`、`motd`、`max-players`、`white-list`、`enforce-whitelist`、`online-mode`、`view-distance`、`simulation-distance`、`level-name`、`level-seed`、`gamemode`、`force-gamemode`、`difficulty`、`hardcore`、`op-permission-level`、`function-permission-level`、`player-idle-timeout`、`enable-status`、`hide-online-players`、`pause-when-empty-seconds`、`spawn-protection`、`allow-flight`、`accepts-transfers`、`log-ips`、`broadcast-console-to-ops`、`enforce-secure-profile`、`max-tick-time`、`network-compression-threshold`、`rate-limit`。名字、默认值、范围照 `DedicatedServerProperties`。这个变更实际用到的是前八个加 `player-idle-timeout`、`enable-status`、`hide-online-players`、`log-ips`；其余先读出来放着，接世界和命令时用。

自己加的项（原版没有）：

| 项 | 默认 | 意思 |
|---|---|---|
| `rmc-websocket-port` | `25566` | WebSocket 听哪个端口；`-1` 不听 |
| `rmc-websocket-path` | `/` | WebSocket 的路径 |
| `rmc-quic` | `true` | 听不听 QUIC（UDP 的 `server-port`） |

`server-port` 和 `rmc-websocket-port` 写 `0` 时由系统分配（测试用）。

`white-list` 的默认值照 26.3 是 `true`：第一次开服谁都进不来，要先在控制台加白名单或改配置，和原版一样；启动时白名单开着又是空的，日志里提醒一行。

`online-mode` 默认值照原版是 `true`，但不做正版验证：读到 `true` 时照离线模式跑，启动日志里写一行。不改默认值，免得文件和原版对不上；记进 `debt.md`，写留言板「要定：」。

## D3 名单文件

照 `StoredUserList`、`UserWhiteList`、`ServerOpList`、`UserBanList`、`IpBanList` 和各自的 `Entry`：文件名、JSON 字段名、日期格式（`yyyy-MM-dd HH:mm:ss Z`）、`expires` 的 `forever`、缺字段时的默认值、读坏文件时的做法、什么时候存盘、过期的封禁什么时候清，都照源码，子代理写的时候在注释里标源码的位置。

日期不引入时间库：自己按格式读写（只有数字和时区偏移），时区一律写 `+0000`，读的时候认任何偏移。

## D4 登录检查

`ServerHooks::can_player_login` 照 `PlayerList.canPlayerLogin` 的次序：玩家封禁 → 白名单 → IP 封禁；满员在 `protocol` 里已经照原版查（`can_bypass_player_limit` 问管理员名单的 `bypassesPlayerLimit`）。原因的语言键照原版，封禁原因、到期时间作参数。

白名单照 `PlayerList.isWhiteListed`：没开白名单、是管理员、或在白名单里。

同名后来者踢掉先来的：`protocol` 已有（`multiplayer.disconnect.duplicate_login`），这里只在真线路上测。

## D5 进来以后

`PlayerJoined` 时（照 `PlayerList.placeNewPlayer` 里和世界无关的部分）：

1. 发 `ClientboundLogin`（实体编号按进来的次序分配，维度 `minecraft:overworld`，`gamemode`、`hardcore`、`view-distance`、`simulation-distance`、`max-players` 取配置）。
2. 给新来的发 `ClientboundPlayerInfoUpdate`（在线的所有人，含自己），给其他人发新来的这一个。
3. 广播系统消息 `multiplayer.player.joined`（参数是名字）。

`PlayerLeft`：给剩下的人发 `ClientboundPlayerInfoRemove`，广播 `multiplayer.player.left`。

`ServerboundChat`：广播系统消息 `chat.type.text`（参数：名字、内容），日志里记一行。`ServerboundChatCommand`：这个变更里回一条 `command.unknown.command`，等 `commands-admin`、联机甲把命令引擎接进来。

其余游戏包收到就丢（空世界）。接世界时这一节整个换成交给 `game`。

## D6 保活、超时、空闲

保活和读超时 `protocol` 已有。空闲超时照 `ServerGamePacketListenerImpl.tick`：`player-idle-timeout` 分钟（0 不踢）内没有"玩家动作"就踢，原因 `multiplayer.disconnect.idling`。空世界里没有移动，这里先把收到任何游戏阶段的包（保活、`pong` 除外）算作动作；接世界后改成照原版 `resetLastActionTime` 的那些地方。管理员不免踢（原版 26.3 也不免，子代理核对源码后照源码）。

## D7 状态查询

原版：握手包带意图 STATUS，切到状态阶段，`status_request` → `status_response`（JSON），`ping_request` → `pong_response`，然后关。这里握手在传输层，没有意图，所以放在登录阶段：

- 上行加 `minecraft:status_request`（空）、`minecraft:ping_request`（`i64`）；下行加 `minecraft:status_response`（`ServerStatus`）、`minecraft:pong_response`（`i64`）。加在登录阶段两张表的末尾，现有包号不变。
- 服务端只在收到 `hello` 之前认这两种；`status_request` 只答一次（照 `ServerStatusPacketListenerImpl.hasRequestedStatus`，第二次断开）；`ping_request` 答完就关。`ServerHooks::status()` 返回 `None`（`enable-status=false`）时直接断开，不回答。登录时限照旧管着这条连接。
- `ServerStatus`：`description: Component`、`players: Option<{max, online, sample: Vec<GameProfile>}>`、`version: {name, protocol}`、`enforces_secure_chat`。字段照原版 `ServerStatus`，图标不做。线上是自己的二进制，不是 JSON。
- `hide-online-players=true` 时 `sample` 是空的（照 `MinecraftServer.buildPlayerStatus`），人数照给。`sample` 最多 12 个（原版 `MAX_STATUS_PLAYER_SAMPLE`）。
- 客户端一侧：`protocol::status::query(connection, protocols, timeout) -> Result<(ServerStatus, Duration), StatusError>`，阻塞到拿到回答和往返时间，给服务器列表在后台线程里用。

`protocol::Component` 为此加一种 `Compound`（几段接起来，照 `MutableComponent.append`）：限时封禁的原因是两段，原来表示不了。线上开头那个字节从布尔变成种类编号，0、1 的意思不变。

## D8 身份证书

`dir/rmc-identity.pem`：没有就 `net::Identity::self_signed` 生成并存下，有就读。客户端按指纹固定（`ServerAuth::Pinned`、`FilePins`），重启后指纹不变才不会被当成换了服务器。文件坏了：启动失败并说明，不悄悄换一个新的。

## D9 控制台和关闭

`console::Console`：一个线程读标准输入，按行放进队列，`run` 每刻取。输入关了（EOF，比如被管道喂了空输入）线程结束，服务器照常跑（原版也是）。

`stop`：`halt()`。收尾照 `MinecraftServer.stopServer` 里和世界无关的部分：所有玩家断开，原因 `multiplayer.disconnect.server_shutdown`；存四个名单文件；关监听。`run` 返回 0。

日志格式：`[HH:MM:SS] [Server thread/INFO]: 内容`，照原版的样子，时间在 Windows 上是本机时间，别处是 UTC（标准库不给时区，不为它加依赖）。IP 在 `log-ips=false` 时写成 `<ip address withheld>`（照原版）。

## D10 测试

- 单元：`properties`、`lists`、`players` 各自的读写和检查，对照数据从原版源码的写法推出，样例文件的内容写在测试里。
- 场景（`crates/server/tests/scenario_dedicated_server.rs`，子代理写）：在临时目录（`rmc-test-` 前缀）起真的 `DedicatedServer`，端口写 0，用 `protocol::ClientConnection` 从 QUIC 和 WebSocket 各连一个；带延迟丢包的用 `net::netsim` 的中继。服务器在测试线程里手动 `tick`，或者另起线程 `run`。
- 程序本身（`server.exe`）起一次：管道喂 `stop`，退出码 0，目录里有五个文件。

## 新依赖

没有新的外部依赖。`server` 加工作区里的 `protocol`、`net`、`world`、`serde_json`。
