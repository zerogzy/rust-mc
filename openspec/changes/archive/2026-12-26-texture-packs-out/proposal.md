## Why

用户 2026-12-26 定：三个材质包（Wild Vanilla、Fresh Ores and Ingots、Saturated Grass）不是原版的，移出底层；"半透明层丢像素的门槛改成和原版一样的0.1吧"。现在 `crates/assets/data/packs.bin` 编在程序里，一打开就盖住了官方贴图，关不掉。

## What Changes

- **BREAKING**（画面）：`packs.bin` 不再编进游戏，底层只用官方 jar 的贴图和模型；草、花、矿物、锭回到原版的样子。`tools/材质包导出/` 一起删掉。
- `entity.wgsl` 里给 Fresh Ores 做的透明度记号（252、253 自己发光，200 不受方向光）去掉。
- 照原版 26.3 做资源包：`run\resourcepacks\` 里的 zip 和文件夹都认，选项里的"资源包"打开选择界面（开、关、排先后、搜索、不兼容提示、打开文件夹），默认都不开；点"完成"当场换上，不用重启。选了哪些存进设置。
- 半透明层（地形和实体）丢像素的门槛从 0.01 改成 0.1。

## Capabilities

### New Capabilities

- `resource-packs`: 认哪些资源包、叠放的先后、叠加层、选择界面、当场换上、存进设置，以及底层自己不带替换原版的贴图。

### Modified Capabilities

（没有。）

## Impact

- `crates/assets`（读资源的先后）、`crates/world/src/visual.rs`（外观表能换）、`crates/client`（菜单页、设置、换包）、`crates/gfx`（地形贴图、材质能换，两个着色器的门槛）。
- 按贴图层号记东西的缓存（精灵、粒子、管道、传送带、界面图标、小地图）要跟着作废。
- 三个材质包的原始 zip 不进仓库，用户自己放进 `run\resourcepacks\`。
