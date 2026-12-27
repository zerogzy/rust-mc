## Why

连着别人的服务器时没有远景；小地图、草木颜色按一片平地算，和实际的世界对不上。这几样在单人里都从本机的地形和改动取数据，联机时本机两样都没有。

`gen-handshake` 以后客户端可以有和服务器一样的地形，再知道哪里被改过，就能和单人一样画。

## What Changes

- 连着服务器、地形建好以后，远景、小地图、大地图、草木和水的颜色都用这份地形。
- 客户端记下手里每一列和生成结果不同的格子，走远以后留着，远景和地图上看得到。
- 没走近过、但别人改过的地方，由服务器补发改动：新包 `rust_mc:level_far`（上行，说自己看多远）和 `rust_mc:level_far_edits`（下行）。由近到远慢慢发，不挤占区块。
- 服务器没给种子、两边不一样时和现在一样：没有远景。由服务器发粗的数据是下一个变更。

玩家看得到的变化：进别人的世界（局域网开放的，或者服务器开了 `rmc-share-seed`）有远景了，地图和颜色对得上。协议版本加一。

## Capabilities

### New Capabilities

- `remote-far`：联机时的远景、地图和草木颜色从哪里来。

### Modified Capabilities

（无）

## Impact

- `crates/world`（`chunks.rs`、`lod.rs`、`wire/far.rs` 新）、`crates/protocol`（`game/chunk.rs`）、`crates/server`（`sync/far.rs` 新、`sync/chunk.rs`、`level_server.rs`、`dedicated.rs`）、`crates/client`（`far.rs` 新、`replica/chunk.rs`、`main.rs` 几行）。
- 不加第三方包，存档格式不变。
