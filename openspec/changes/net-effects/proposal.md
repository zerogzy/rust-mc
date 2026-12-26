# net-effects：声音和粒子走包

## Why

世界里发生的事该放什么声音、什么粒子，现在由客户端直接从权威一侧一刻的返回值（`Ticked`）里拿。联机时客户端拿不到这个返回值，别人炸了一个东西，听不见也看不见。内嵌服务端（总任务 ④）剩下的就是这一批。

## What Changes

- 服务端把一刻里的表现（`Show`）变成包，按原版的远近发给各个玩家：`ClientboundSound`、`ClientboundStopSound`、`ClientboundLevelParticles`、`ClientboundLevelEvent`、`ClientboundExplode`、`ClientboundBlockEvent`。
- 原版没有对应包的表现（蹦床、马桶、枪的弹道等 15 种）走自己的一种包 `rust_mc:show`。
- 客户端收包，攒在副本里，走完一刻时照着放；不再读 `Ticked` 里的表现。单人同一条路。
- 声音和粒子的包里直接写名字，不写注册表编号：现在两端没有同步过这两张表。协议版本加一。
- 顺带修一处错：装了枪的那一套以后，烟花每刻走两步，放得比原版快一倍。

玩家看得到的变化，都是改成原版的样子：烟花放完的时间恢复正常；喷溅药水碎开的位置对齐到方块；太远的声音和粒子不再收到（本来也听不见、看不见）。

## Capabilities

### New Capabilities

- `net-effects`：声音、粒子和别的一次性表现怎么从服务端到客户端，发给谁，客户端什么时候放。

### Modified Capabilities

无。

## Impact

- `crates/protocol`：`game/level.rs`、`game/misc.rs` 的声音和粒子字段，新包 `game/show.rs`，版本号。
- `crates/server`：新文件 `effects.rs`，`level_server.rs` 加一个入口。
- `crates/client`：新文件 `replica/effects.rs`，`fx.rs`、`guns/mod.rs`、`camera.rs`、`tick_rate.rs` 改取数。
- `crates/game`：`Show` 本身不变，`Ticked` 不变。
- 叠在 `net-commands` 上；`entity-sync` 也改 `replica/mod.rs`、`camera.rs`，后合的那个解冲突。
