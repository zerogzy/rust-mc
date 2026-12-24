# 提案：vanilla-terrain

## Why

`crates/levelgen` 已经能算出和原版 26.3 一致的地形，但没有接进游戏。底层要恢复原版地形，先要有原版那样的世界生成器接口、按维度类型变化的世界高度，再把原版主世界接成一个能选的世界预设。这是第一步。

## What Changes

- 世界生成器接口，照 26.3 的 `ChunkGenerator`、`WorldPreset`、`LevelStem`、`DimensionType`。生成器和预设可以注册，模组也能注册。现有的真实地球、超平坦变成接口后面的两个实现，行为不变。
- 世界高度按维度类型的 `min_y`、`height`。原版世界是 −64 到 320，现有两种仍是 0 到 2048。
- 新的世界预设 `minecraft:normal`：地下实心的原版地形，带群系、地表规则、海水、基岩底。
- 原版方块名到引擎方块的对照表。
- 群系进游戏：颜色、雨雪、生物、模组地物、`if biome` 按原版群系。
- 原版世界有远景。
- 存档记预设、生成器、维度类型；旧存档照常打开。
- 新建世界界面能选预设。默认预设不变。

## Capabilities

### New Capabilities

- `world-generator`：生成器和预设的注册、选择、存档。
- `world-height`：世界高度按维度类型，负高度。
- `vanilla-terrain`：原版主世界的地形、群系和远景。

### Modified Capabilities

无。

## Impact

- `crates/world`（高度、地形入口、区块流、光照、网格、远景、地物）、`crates/sim`（`View` 加高度，写死 0 和 2048 的地方）、`crates/client`（存档、新建世界、相机、地图、染色）、`crates/gfx` 和 `shaders`（气候颜色图的格距）、`crates/modapi`（注册入口）、`crates/levelgen`（加取样入口）。
- `world` 新依赖 `levelgen`。
- 存档只加可缺省的字段，版本号不变。
- 不做：树和花草、结构、beardifier、含水层、洞穴、矿、深板岩、下界、末地、数据包改世界生成；真实地球不搬出 `crates/world`；不改默认预设。
