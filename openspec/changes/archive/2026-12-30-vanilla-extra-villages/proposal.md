# 装上原版扩展模组就有村庄

## Why

底层只启用数据包和模组 jar 里的结构集，官方的一个都不启用（规格 `vanilla-structures`）。`vanilla_extra` 装上要是完整的原版，村庄要照 26.3 长出来：五种样子和各自的僵尸村庄，箱子里有东西，干草堆和树也在。

## What Changes

- 模组能点名启用官方 jar 里的结构集，`vanilla_extra` 点 `minecraft:villages`。不装它时和现在一样，一个都不启用。以后的掠夺者前哨站、地下结构照样点名就行。
- 结构里的地物片（干草堆、西瓜堆、树、花、仙人掌……）放出来。现在跳过、只计数。
- 结构里的方块实体带数据：箱子的战利品表和种子照原版，第一次打开时才出东西。现在箱子是空的。
- 结构里的方块泡在水里时照原版含水。现在不看。
- 模板里的 `cave_air`、`void_air` 当空气写。现在当成引擎没有的方块，跳过。

## Capabilities

### New Capabilities

- `vanilla-extra-villages`：装上 `vanilla_extra` 时的村庄。

### Modified Capabilities

- `vanilla-structures`：官方结构集能由模组启用；地物片、方块实体数据、含水。

## Impact

- `crates/world`（生成器登记处、`vanilla/structures.rs`、`vanilla/decor.rs`、`chunks.rs`）、`crates/levelgen`（装饰的入口）、`crates/sim`（`Registrar`、方块实体数据、`/place`）、`crates/game`、`crates/server`、`crates/client`（取走刚生成的数据）、`mods/vanilla_extra`。
- 装了 `vanilla_extra` 的老世界：去过的地方不变，没去过的地方开始有村庄。
- 建世界多读一次结构数据，村庄附近的区块生成变慢，数字见 `bench.md`。
