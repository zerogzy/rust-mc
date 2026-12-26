## Why

用户 2026-12-26 02:58 要求原版命令全部移植完。和地形有关的还缺五条：`/locate biome`、`/locate poi`、`/place feature`、`/place template` 的镜像、`/fillbiome`（范围见冲刺第六波的「地形会话」一节）。`/locate structure`、`/place structure|jigsaw|template` 在 `terrain-structures` 里做完了。

## What Changes

- **`/locate biome <群系或 #标签>`**：照原版 `BiomeSource.findClosestBiome3d`，半径 6400、水平每 32 格、竖直每 64 格取样，螺旋向外找第一个。
- **`/locate poi <兴趣点或 #标签>`**：照原版 `PoiTypes` 的 21 种，在半径 256 格里找最近的一个。
- **`/place feature <地物> [<位置>]`**：在世界里当场放一个原版地物（树、冰刺、珊瑚……）。
- **`/place template … <mirror>`**：镜像 `none`、`front_back`、`left_right` 都能用。
- **`/fillbiome <from> <to> <群系> [replace <群系或 #标签>]`**：改一片的群系。改过的存进世界；天气、刷怪、`execute if biome` 和草木颜色都照改过的来。
- `UNDONE` 去掉 `fillbiome`，`locate`、`place` 的占位子命令去掉。
- 视图 `commands:terrain`。

## Capabilities

### New Capabilities

- `commands-terrain`: 找群系、找兴趣点、放地物、镜像放模板、改群系这几条命令，以及改过的群系怎么存、影响什么。

### Modified Capabilities

- `vanilla-structures`: 「放结构的命令」里镜像不是 `none` 就报错的那一句改成能用。

## Impact

- `crates/levelgen`（按点找群系、改一个区块的群系）、`crates/structure`（方块状态的镜像）、`crates/world`（生成器接口、`vanilla.rs`）、`crates/sim`（`commands/cmd/`）、`crates/game`（世界接口转发）、`crates/client`（存 `biomes.json`、颜色图重算、视图）。
- 存档多一个文件 `biomes.json`（没用过 `/fillbiome` 的世界没有）；旧存档照常读。
- 没用过 `/fillbiome` 的世界，生成和查群系的结果不变。
- 联机：改过的群系要另外发给客户端，这次不做，记 `debt.md`。
