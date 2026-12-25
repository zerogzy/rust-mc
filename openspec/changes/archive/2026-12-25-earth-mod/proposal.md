# 提案：earth-mod

## Why

用户 2026-12-24 定：真实地球地形移出去做成模组，底层恢复原版地形。原版地形（预设 `minecraft:normal`）已经能玩，真实地球还写在 `crates/world`、`crates/client` 里，也还是新建世界的默认。这是"老模块一个变更迁一个"里的一次迁移。

## What Changes

- 真实地球搬成模组 `real_earth`，放 `mods/real_earth/`：地形数据（原来的 `crates/earth`）、生成器、自然植被、柯本气候、选地点的选项、地图的底图和地名都跟着它走。它在 `crates/modlist` 里，默认装着。
- 底层留下通用的口子：预设和生成器的别名、预设自己的新建世界选项、地图的数据来源，区块生成器的几个可选方法（树冠、颜色图、数据下载情况、出生朝向）。命名照 26.3 和 NeoForge，没有对应的写明是自己起的。
- **新建世界的默认预设改成 `minecraft:normal`**。真实地球的预设 id 改成 `real_earth:earth`，老名字 `rmc:earth` 是别名，一直读得进。
- 没装 `real_earth` 时，真实地球的老世界打不开，提示缺哪个模组，存档一个字节都不改。
- 测试、测试视图、跑分都写明预设，不靠默认值。
- `crates/world`、`crates/client` 不再依赖真实地球，有测试守着。

真实地球地形本身的行为一点不改：逐方块一样，画面、地图、新建世界的选项页也一样。

## Capabilities

### New Capabilities

- `earth-mod`：真实地球模组：预设、别名、缺模组时的处理、选地点、地图的数据来源、依赖的界线。

### Modified Capabilities

- `world-generator`：自带的预设去掉真实地球、默认换成 `minecraft:normal`；登记时能加别名；缺模组的存档。

## Impact

- 搬走的：`crates/earth`，`crates/world` 的 `flora.rs` 和 `terrain_gen.rs` 里真实地球那部分、`climate.rs` 的柯本那部分、`tint.rs` 的真实地球那部分，`crates/client/data/map` 的 `world.bin` 和 `places.tsv`。
- 改的：`crates/world`（`generator.rs`、`lod.rs`、`tint.rs`、`visual.rs`）、`crates/sim/src/hooks/generator.rs`、`crates/modapi`、`crates/client`（新建世界界面、地图、`session.rs`、`save.rs`、`main.rs`）、`crates/assets/src/bake.rs`（不再烘焙柯本气候的颜色）。
- 存档格式不变：真实地球的世界照旧写 `earth-2` 加经纬度，旧版游戏也还能开。
- 不做：真实地球地形的任何改动；引擎自带的矿 `ore.rs`、五个气候带、枝干方块和树形（树苗也用）留在底层，见 design.md；原版地形的远景提速、生物名单、出生点。
