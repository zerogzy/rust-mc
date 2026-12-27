## Why

`remote-far` 以后，服务器给了种子才有远景。专用服务器默认不给种子，两边装的模组不一样时给了也不能用，这些时候仍然没有远景，小地图是一片底色，草木按平原的颜色画。`docs/总纲/计划.md` 定的是：不给种子时远景由服务器发粗的数据（地面高度、颜色）。

## What Changes

- 客户端没有和服务器一样的地形时，画远景、地图要哪一片，就向服务器要哪一片：每 4 格（远处更稀）一个点，有地面高度、水面、地面方块、树冠；草木和水的颜色每 32 格一个点。
- 远处被人改过的地方照改过的样子发；发过的又改了，补发。
- 小地图上，手里有的区块照真的方块画，没有的照粗的画。
- 新包 `rust_mc:level_sketch_wanted`（上行）、`rust_mc:level_sketch`（下行），协议版本加一。

玩家看得到的变化：连不给种子的服务器也有远景和地图，比给种子的粗：视距外每 4 格一个台阶。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `remote-far`：没有和服务器一样的地形时，从「没有远景」改成「照服务器发的粗数据画」。

## Impact

- `crates/world`（`sketch.rs` 新、`generator.rs`、`terrain_gen.rs`、`tint.rs`、`lod.rs`）、`crates/protocol`（`game/chunk.rs`）、`crates/server`（`sync/sketch.rs` 新、`sync/chunk.rs`、`level_server.rs`、`dedicated.rs`）、`crates/client`（`far.rs`、`tint.rs`、`map/bake.rs`、`replica/`）。
- 不加第三方包，存档格式不变。
