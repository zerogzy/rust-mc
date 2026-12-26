# 提案：earth-ores

## Why

用户 2026-12-26 10:40 定：按离地深度放矿跟着 `real_earth` 走。底层默认的地形是原版的，矿以后照原版的地物放；这套"深浅按离地面多深算"的矿只有真实地球在用，却还写在 `world` 里。

## What Changes

- `crates/world/src/ore.rs` 搬到 `mods/real_earth/src/ore.rs`，放出来的矿逐格不变。
- `BandFeatures`（给按气候带分地物的生成器用的那个工具）改成由生成器把自己的矿交给它，接口是 `BandOres`。
- 模组用 `neoforge:remove_features` 去掉自带的矿照旧能用；规则表只记原版的放置名，哪些名字真有矿由生成器说。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `earth-mod`：加一条"矿跟着模组走"。

## Impact

- `crates/world`（`worldgen/`、`lib.rs`）、`crates/modapi`、`mods/real_earth`。
- 玩家看不出变化；存档格式不变。
- 沉浸工程、通用机械的 17 行矿暂时也在真实地球的表里，等那两个模组搬出底层时跟着走。
