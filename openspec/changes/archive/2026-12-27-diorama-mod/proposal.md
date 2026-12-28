# 世界地图和小地图搬成模组

## Why

世界地图、小地图、路标是照模组 Diorama 的画法做的，原版没有，代码、按键、设置都写死在客户端。用户 2026-12-26 定：底层里不是原版的搬进 `mods/`，默认不装。

## What Changes

- 模组接口补几个口子：每帧画之前、之后的事件（带着这一帧的世界），画图接口的变换、裁剪和地图图块，模组自己算的贴图，界面里的输入框（输入法、剪贴板），命令行工具。
- 新模组 `mods/diorama`：出图、图块、大地图界面、小地图、路标、五个按键、`--map-bake`、`--map-world` 搬进去，加进 `modlist::OPTIONAL`，默认不装。
- 沉浸原油投影仪的「镜像投影」以前写在开地图的键里，改成自己的按键，默认还是 M。
- **BREAKING**：地图的设置从 `options.json` 挪到模组的配置 `diorama.json`，以前改过的回到默认；路标文件 `waypoints.json` 不变。命令行出图要另外带上 `--mods real_earth,diorama`。

## Capabilities

### New Capabilities

- `mod-client-frame`：每帧事件、画图的变换和裁剪、自己算的贴图、输入框、命令行工具。
- `diorama`：世界地图、小地图、路标。

## Impact

`crates/modapi/src/client/`、`crates/client/src/{main,modframe,screens,uiwire,options,curio}.rs`、`crates/client/src/gui/{canvas,modgfx}.rs`、`crates/modlist`、`mods/diorama`、`docs/总纲/计划.md` 的地图一节。`earth-mod` 的「地图的数据来源」要求不变，「找地名」「出处」两个场景的测试跟着界面挪进模组。
