# net-maps：地图的画面和标记走包

## Why

联机时手里、展示框里的地图是空的：地图在服务端画，画面没有告诉客户端（`demo/联机剩下的.md` 第 7 条）。客户端现在直接读世界里的地图，标记也自己算，换成连服务器就两样都没有。

## What Changes

- 服务端把身上带着的、展示框里挂着的地图用 `ClientboundMapItemData` 发给玩家：头一次发整张，之后只发改过的那一块矩形。
- 标记由服务端算：带着这张图的每个人、挂着它的展示框。照原版，变了才发，最快 5 刻一次。
- 客户端的地图都从包里来，单人也走这条路，不再读世界里的那份。
- 协议里已有这个包，版本不变。

玩家看得到的变化，都是照原版 26.3：标记最快 5 刻动一下、落在半个像素上，原来是跟着人平滑地动；带着同一张图的别人也有标记。

## Capabilities

### New Capabilities

- `map-sync`：地图的画面和标记怎样从服务端到客户端。

### Modified Capabilities

无。

## Impact

- `crates/server`：新的 `sync/map.rs`，`sync/entity.rs` 或 `level_server.rs` 每刻调它。
- `crates/sim`：`map.rs` 的标记改成原版的种类和字节。
- `crates/client`：新的 `replica/maps.rs`；`things.rs`、`hand.rs`、`curio.rs`、`main.rs` 画地图时从副本取。
