# net-block-effects：别人放方块、敲方块、走路的声音和挖掘的裂纹

## Why

联机时旁边的人放方块、敲方块、走路、弄坏工具都没有声音，也看不出他在挖哪一格：这些由动手的人自己的客户端放，服务端没有告诉别人（`demo/联机剩下的.md` 第 4、5 条）。

## What Changes

- 声音可以写明不发给谁。放方块、脚步、游泳、工具坏掉的声音由服务端发给够近的别人，动手的人照旧自己当场放。
- 挖掘中每刻的碎屑和每 4 刻的敲击声改由服务端发世界事件 2019、2020，挖的人也照收到的放。开始挖的那一下仍由挖的人自己放，别人听不到。
- 裂纹阶段变了就发 `ClientboundBlockDestruction` 给 32 格内的别人，挖完、停手、离开时发一个清掉的。客户端能同时画几处裂纹，20 秒没有更新的自己去掉。
- 协议不加新包，版本不变。

玩家看得到的变化，都是照原版 26.3：联机时自己敲方块的声音和碎屑要等服务端发来，延迟高时晚一点。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-effects`：加上别人动手的声音、挖掘的世界事件和裂纹。

## Impact

- `crates/sim`：脚步的判断从 `client/src/fx.rs` 搬过来，两端共用。
- `crates/server`：`effects.rs`、`level_server.rs`。
- `crates/client`：`fx.rs`、`camera.rs`、`replica/effects.rs`、`main.rs`。
- `crates/gfx`：`terrain.rs`、`terrain.wgsl`、`cull.wgsl`、`pack/entity.rs` 的裂纹从一处变成几处。
