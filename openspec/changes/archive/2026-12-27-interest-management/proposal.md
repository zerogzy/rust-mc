# 按距离发实体

## Why

现在服务端把世界里所有的生物、掉落物、飞着的东西和玩家，每刻都和每个人比一遍、发给每个人。人一多、世界一大，流量和服务端的开销都按"人数 × 实体数"涨；客户端还会收到自己没有加载的区块里的实体。

## What Changes

- 每类实体有自己的跟踪范围，照 26.3 `EntityType`；超出范围、超出这个人的视距、或者那一列还没发给他的，不发，已经发过的去掉。
- 位置隔几刻发一次，照 26.3 的更新间隔；中间几刻的位置打成一条路径一起发，客户端按刻放出来。
- 接上 `server.properties` 的 `entity-broadcast-range-percentage`。
- 单人不变：范围不限、每刻发。

不做：声音和粒子按距离发，`net-effects` 已经做了（声音 16 格起，世界事件 64 格）。

## Capabilities

### New Capabilities

- `interest-management`：每个人收得到哪些实体、多久收一次。

### Modified Capabilities

无。

## Impact

- `crates/server`：`sync/` 的 `entity.rs`、`item.rs`、`player.rs` 和 `mod.rs`，新 `sync/interest.rs`；`properties.rs`。
- `crates/client`：`replica/entity.rs` 按刻放出路径。
- 协议不加包，用已有的 `PositionPath::Stepped`。
