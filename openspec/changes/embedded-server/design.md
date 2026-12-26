# 设计

## D1 服务端对象

`server::Server`（`crates/server/src/level_server.rs`，`lib.rs` 转出）。联机丙的专用服务器也在这个 crate，占 `dedicated`、`players`、`lists`、`properties`、`console` 和 `main.rs`；我占 `level_server.rs` 和 `sync/`。

- 里面是协议框架的 `ServerConnectionListener` 加每个玩家一份 `ServerPlayer { connection, profile, seen }`。`seen` 是已经发给这个玩家的内容，用来算这一刻要发什么。
- `Server::new(listener: net::Listener, options: ServerOptions) -> Result<Server, ProtocolError>`：监听由调用方给，专用服务器给开了端口的，单人给内存的。
- `Server::embedded(profile) -> Result<(Server, ClientConnection), String>`：`Listener::memory` 加 `connect_local`，两端的包表都用 `Protocols::game`，来回调两端的 `tick`、`process`，直到客户端收到 `Joined`、服务端收到 `PlayerJoined`。来回次数有上限，超过就返回错误，不死等。
- `receive(&mut self, game: &mut Game, hooks: &mut dyn ServerHooks) -> Vec<ServerEvent>`：收连接上的事件。事件照原样交回，专用服务器进出时发玩家列表、转发聊天要用。登录检查、服务器列表的状态由调用方的 `hooks` 决定；单人用 `EmbeddedHooks`，都放行。进来的玩家建 `ServerPlayer`，离开的去掉。
- `send(&mut self, game: &Game)`：一刻走完，对每个玩家调各类的 `tick`（他那边自己往前走一刻）和 `send`。`send_changes`：不在一刻里的改动，只比不走。

`Game` 这一批仍在 `Controller` 里，由参数传进来：`client` 里 `camera.game` 有几百处，别的线也在改同样的文件，现在搬会互相撞。画面都改读副本以后，`Game` 才搬进 `Server`（`server-thread` 之前）。

档案用固定的名字 `Player` 和按名字算的离线 UUID。真的玩家名等 `players` 那一步。

## D2 一刻的先后

同一线程：`server.receive` → `Game::tick` → `server.send` → `replica` 往前走一刻、收包 → 本地的声音粒子（`ticked`）。

内存通道当场送到，所以同一刻里发的同一刻就写进副本，画面不晚一刻。等地形加载时（`Game::wait`）世界时间也在走：`wait` 之后同样发一次、收一次。面板上改时间、天气发生在两刻之间：每帧开头比一次，有变化就发。

刻速超过 20 或冲刺时一帧里多走几刻世界（`Game::world_only_tick`），每走一刻也这样发一次、收一次。冻结着（`tick freeze`）时时间的走速是 0，天气不变，不发。

## D3 副本

`client::replica::Replica`，挂在 `Controller::replica`。一类一个文件、一个字段。接一类包改三处：

1. `crates/server/src/sync/<类>.rs`：`Seen` 里的那一份和 `send`；
2. `crates/client/src/replica/<类>.rs`：副本和收包；
3. 两边 `mod.rs` 各登记一行。

文件名和 `crates/protocol/src/game/` 的一样。时间和天气在 `level.rs`。

收到没人认的包：测试里断言没有，运行时记一次日志，不断开。

## D4 时间

- 服务端的 `Time` 有上一刻的时刻和现在的时刻，差就是这一刻的走速。`ClockNetworkState { total_ticks, partial_tick, rate }` 由它拆出来。
- 服务端给每个玩家记着"他的时钟现在应该走到哪"，每刻按上次发的走速推进，和真的差超过 0.001 刻或者走速变了就发。两刻之间补发时看不出走多快，走速照上一次的，不对的话下一刻会改。照原版另外每 20 刻发一次只带 `game_time` 的。
- 客户端：每刻 `old = now; now += rate`；收到时钟就 `now = 收到的时刻; old = now - rate`。这样平常走、变速、跳到某一刻都和服务端的 `view(pt)` 一样；只有睡到早上停住的那一刻，插值的起点不同，差在一刻以内。
- 时钟编号：`world_clock` 注册表里主世界是 0 号。注册表还没同步，两端用同一个常量。

## D5 天气

- 雨、雷的强度这一刻变了就发 `RainLevelChange`、`ThunderLevelChange`，下雨的开关变了发 `StartRaining`、`StopRaining`，照 `ServerLevel.advanceWeatherCycle`。
- 副本里存 `old` 和现在的强度，`levels(pt)`、`is_raining`、`is_thundering` 用 `sim::weather::Weather` 原来的函数，不另写一份。
- 地面湿了多少（光影用）是画面自己的量，客户端照原来的式子每刻自己算（`Weather::soak`，从 `advance_weather` 里分出来）。雨的强度平常一刻只变 0.01；一下子跳到最大的（刚进世界时正下着大雨）就当已经湿透，和现在读档时一样，强度也不从原来的值过渡。
- 闪电照亮天空的 `flash`：原版是客户端看到闪电实体以后自己加的。闪电归"生物和掉落物"那一批，这次仍直接读 `Game`，记 `debt.md`。

## D6 守护

`client` 的一条测试读源码：除了存档、面板、测试视图，渲染代码里不再出现 `game.time`、`lv.weather`（`flash` 那一处例外写在名单里）。

## 新依赖

没有新的外部依赖。
