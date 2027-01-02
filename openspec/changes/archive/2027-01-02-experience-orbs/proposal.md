# 提案

## Why

玩家的经验、经验条、`/experience` 都有了，但是没有经验球，靠玩得不到一点经验。附魔台、铁砧要花经验，经验修补要靠经验球，药水那边的附魔之瓶也在等它。

## What Changes

- 加经验球：按 26.3 `ExperienceOrb` 拆成几种大小、合并、飞向玩家、被捡走、6000 刻消失、随存档；联机同步，画出来，捡的时候飞向玩家并响一声。
- 得经验的办法：挖矿石和刷怪笼、打死生物、繁殖、玩家死亡、从熔炉（高炉、烟熏炉）取成品或者拆掉它。
- 附魔的 `block_experience`（精准采集挖矿不给经验）、`mob_experience`、`repair_with_xp`（经验修补）三种效果从"认得但不管用"变成管用。
- 熔炉记住烧过哪些配方（`RecipesUsed`），随存档。
- 模组接口照 NeoForge：`BlockDrops` 带上要掉的经验，方块行为加 `exp_drop`，事件 `LivingExperienceDrop`、`PickupXp`、`XpChange`、`LevelChange`，生物类型能登记给多少经验。
- 联机协议加一种物件，小版本加一。

## Capabilities

### New Capabilities

- `experience-orbs`: 经验球从生成到被捡走、怎么同步和画、哪些事给多少经验、和附魔及模组事件的关系。

### Modified Capabilities

- `player-experience`: 玩家死亡时按等级掉经验。
- `player-bow`: 射死生物时也掉经验球。

## Impact

- `crates/sim`：新文件 `orb.rs`；`level.rs`（破坏方块、爆炸、熔炉）、`uses.rs`、`mob/`、`experience.rs`、`rules/jar.rs`、`hooks/mod.rs`、附魔效果。
- `crates/game`：每刻走经验球、玩家碰到、死亡、取成品。
- `crates/server`、`crates/protocol`、`crates/client`、`crates/gfx`：同步、存档、画、声音。
- `Level` 多一个字段 `orbs`，和多个世界（`level-set`）的字段清单要对上。
- 附魔之瓶（药水）、村民交易和砂轮给的经验（村民、本线后面的变更）用这里的 `award`。
