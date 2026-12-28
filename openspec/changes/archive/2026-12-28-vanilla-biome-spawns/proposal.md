# 原版世界按群系名单生成生物

## Why

原版世界（`minecraft:normal`）有真正的群系，自然生成却还把群系归成五个气候带，按带的名单放动物：沙漠边上的平原、河、蘑菇岛都和原版不一样，模组的群系修改器也只认气候带。用户 2026-12-27 定了照原版按群系名单生成（`docs/冲刺.md`「续期」第 26 条 ④）。

## What Changes

- 每个群系的生成名单、`spawn_costs`、区块生成时放动物的概率从官方 jar 的 `worldgen/biome/*.json` 读。
- 有群系的世界改用原版 26.3 `NaturalSpawner` 的做法：新进范围的区块照 `spawnMobsForChunkGeneration` 放一次动物；之后按分类、全局上限、每个玩家的上限逐区块尝试。
- NeoForge 的群系修改器（`add_spawns`、`remove_spawns`、模组自己登记的类型）在这种世界里按真正的群系回答，群系标签用官方 jar、模组 jar 的，加上 NeoForge 自带的 `c:` 群系标签。
- 没有群系的世界（真实地球、超平坦）不变，照旧按气候带。

## Capabilities

### New Capabilities

- `biome-spawns`：原版世界的自然生成。

### Modified Capabilities

- `vanilla-terrain`：「群系的天气和生物」不再把群系归成气候带来挑生物。
- `entity-types`：「自然生成的登记」写明气候带只用在没有群系的世界。

## Impact

- `crates/world`（`biome.rs`、`chunks.rs`、数据 `neoforge_biome_tags.json`）、`crates/sim`（`level.rs` 的 `View` 加两个只读方法、`mob/`、`hooks/`）、`crates/game`、`crates/server`、`crates/client` 里转发 `View` 的地方，`tools/生物导出`。
- 不改联机协议，不改存档格式。
- 引擎里没有的 46 种原版生物不生成，抽中它们时这一次什么也不放，见 `debt.md`。
