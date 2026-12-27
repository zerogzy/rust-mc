## Why

`计划.md`「6. 联机」的加速要客户端拿到种子、自己生成地形，服务器只发改动。前提是两端算出来一样：`gen-determinism` 保证了算法逐位相同，还差两端确认"用的是同一份东西"，和把种子交给客户端。远景、小地图（#23）和只发改动（#22）都要先有这一步。

用户 2026-12-26 09:30 定：给不给种子做成服务器配置，专用服务器默认不给，单人对局域网开放默认给；整列下发一直是底。

## What Changes

- 算生成器指纹：引擎里决定生成结果的源码和数据、官方 jar、启用的数据包、装着的模组，任何一样不同，指纹就不同。
- 新包 `rust_mc:level_generator`（下行）：指纹、种子、主世界的生成器和它的设置。服务器愿意给种子、而且这个世界只凭种子就能算出来时才发。
- 新包 `rust_mc:level_generator_ready`（上行）：客户端指纹一样、地形也建好了，告诉服务器。
- `server.properties` 加 `rmc-share-seed`，默认 `false`；局域网开放默认给。
- 客户端在后台线程建地形，建好放在副本里等别的功能取用。指纹不同、建不出来的照旧玩，日志里写原因。

画面和玩法不变。协议版本加一。

## Capabilities

### New Capabilities

- `gen-handshake`：两端确认能算出一样的地形，服务器把种子交给客户端。

### Modified Capabilities

（无）

## Impact

- `crates/world`（加 `build.rs`，`generator.rs`）、`crates/server`（`world/recipe.rs` 新、`session.rs`、`sync/chunk.rs`、`dedicated.rs`、`properties.rs`、`lan.rs`）、`crates/protocol`（`game/chunk.rs`）、`crates/client`（`replica/generator.rs` 新、`session.rs`、`main.rs`）。
- 不加第三方包，存档格式不变。
