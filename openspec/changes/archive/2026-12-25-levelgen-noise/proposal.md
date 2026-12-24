# 提案：levelgen-noise

## Why

底层要恢复原版 26.3 的地形（第四波范围）。现在的地形按真实地球数据按列生成，没有原版的噪声、密度函数、群系和地表规则。先把这些算法写成单独的 crate，和原版逐位核对，后面的变更再接进游戏。

## What Changes

- 新 crate `crates/levelgen`，不接进游戏，别的 crate 都不依赖它。
- 随机数和噪声：Xoroshiro、Legacy、按位置和按名字派生、各种噪声，和 26.3 逐位一致。
- 从本机官方 jar 读 `data/minecraft/worldgen/` 的 json：密度函数、噪声、噪声设置、地表规则、群系。不打包。
- 密度函数的全部类型、样条、分格采样和插值。
- 主世界的多重噪声群系，四分之一格放大到方块。
- 地表规则（26.3 叫 `MaterialRules`、`MaterialSystem`）。
- 两种取法：完整（带洞穴密度）和底层（地下实心）。
- `tools/地形导出`：用官方 jar 自己的代码导出对照数据，导出的数字进仓库。
- 单线程一个区块的耗时，和现有地形比。

## Capabilities

### New Capabilities

- `levelgen-noise`：随机数、噪声、密度函数、噪声设置、填方块的两种取法。
- `levelgen-biomes`：多重噪声群系源和放大。
- `levelgen-surface`：地表规则。

### Modified Capabilities

无。

## Impact

- 新增 `crates/levelgen`、`tools/地形导出`；`tools/ci/test.ps1` 的本机清单加读官方 jar 的测试；`Cargo.lock`。
- 不改游戏的任何行为。
- 不做：接进游戏、含水层、矿脉、雕刻洞穴、地物、结构、世界高度改造；下界和末地的设置只保证读得进来。
