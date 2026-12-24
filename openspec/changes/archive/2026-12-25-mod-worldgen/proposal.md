# Proposal

## Why

矿脉、树、植被都写死在 `crates/world/src/ore.rs`、`flora.rs`，模组没有办法往世界里加矿石或别的地物。模组要加自然生成的生物，也得自己登记群系修改器的解析函数，NeoForge 自带的几种类型引擎不认。加矿石、加生物是内容模组最常见的两件事，用户 2026-12-24 定了"缺的接口补齐"放进冲刺，这是其中一块，范围照第三波的 `mod-worldgen` 小节。

## What Changes

- 地物类型的登记（照 26.3 `Registries.FEATURE_TYPE`）：模组登记自己的地物类型，写放置代码。
- 从 jar 读地物：`data/<命名空间>/worldgen/feature/`、`placed_feature/`。范围里写的 `configured_feature/` 在 26.3 已经没有了（`ConfiguredFeature` 并进了 `Feature`，注册表 `worldgen/feature`），照 26.3 做，读到旧目录写一条警告。
- 原版地物类型接上 `minecraft:ore`；放置修饰器接上 `count`、`height_range`、`in_square`、`rarity_filter`、`biome`。别的写警告、跳过那个文件。
- NeoForge 自带的群系修改器：`neoforge:add_features`、`remove_features`、`add_spawns`、`remove_spawns`。`remove_features` 也能去掉引擎自带的原版矿石。
- 新地物只进新生成的区块：存档里多一个 `generated.json`，记每个区块是在哪一组地物下生成的。旧游戏读新存档、新游戏读旧存档都不受影响。
- 试点：Waddles 的群系修改器照 jar 核对；矿石和自定义地物用 `crates/modtest` 的测试模组验证，有截图。
- 不装带地物的模组时，生成结果一个方块都不变。

## Capabilities

### New Capabilities

- `mod-worldgen`：地物类型的登记、地物和放置的 json、矿石、NeoForge 自带的群系修改器、确定性、旧区块不动。

### Modified Capabilities

（没有。照 `docs/冲刺.md` 的例外 6，不改已有能力的规格。）

## Impact

- `crates/world`：新模块 `worldgen`（表、放置、矿石、json）、`generated`（哪些区块已生成）；`ore.rs` 每行写上原版放置名、能按气候带关掉；`terrain_gen.rs`、`stream.rs` 接线；`Band` 从 sim 挪到 `climate.rs`（sim 原路径重新导出）。
- `crates/sim`：新文件 `hooks/worldgen.rs`；`hooks/entity.rs` 认 NeoForge 自带的类型；`mob/mod.rs` 名单为空时不生成。
- `crates/client`：`save.rs`、`session.rs` 读写 `generated.json`；试玩视图 `worldgen:*`（要开 `testmods` 特性编译）。
- `crates/modapi`、`crates/modtest`：导出和测试模组。
- 世界生成是热路径，性能只记数字。
