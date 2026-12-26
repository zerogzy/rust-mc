# 真实相机搬成模组

## Why

镜头长在头上、低头看见自己的身体，是模组「真实相机」（`realcamera`）的，算法、按键、整页设置都写死在客户端；原版没有。

## What Changes

- 模组接口加一个登记第一人称镜头的口子：每帧给玩家的头、眼睛、朝向，模组答镜头挪到哪、朝哪、身体怎么画。
- 新模组 `mods/realcamera`：镜头的算法、12 个按键、配置搬进去，加进 `modlist::OPTIONAL`，默认不装（用户 2026-12-26 定）。
- 底层留下"按给定的镜头画自己的身体"，没有模组登记时一律是原版的第一人称。
- **BREAKING**：设置里的 Real Camera 页和它在 `options.json` 里的值没有了，改在模组的配置文件 `realcamera.json` 里设；按键在按键设置里照旧能改。

## Capabilities

### New Capabilities

- `camera-controller`：模组管第一人称镜头。
- `realcamera`：真实相机的玩法。

## Impact

`crates/modapi/src/client/`、`crates/client/src/{camera,realcam,options,main}.rs`、`crates/client/src/gui/menu/`、`crates/modlist`、`mods/realcamera`。
