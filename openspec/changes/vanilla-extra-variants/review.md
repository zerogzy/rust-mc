# 审查记录：vanilla-extra-variants

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/variants.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 尸壳 | 打中让人饿 | mod `husk_makes_you_hungry` |
| | 不怕太阳 | mod `husk_does_not_burn` |
| | 泡在水里变僵尸 | mod `drowned_husk_turns_into_a_zombie` |
| 沉在水里 | 四格深的水 | mod `undead_sink` |
| | 走得上岸 | mod `undead_walk_out_of_a_pond` |
| 带药效的箭 | 各带各的 | mod `arrows_carry_effects` |
| | 没伤到不加 | mod `no_damage_no_effect` |
| | 焦骸不怕虚弱 | mod `parched_ignores_weakness` |
| 骷髅变流浪者 | 冻够了 | mod `frozen_skeleton_turns_into_a_stray` |
| | 中途出来 | mod `leaving_the_snow_starts_over` |
| | 冻到一半存档 | client `saved_variants_come_back_the_same` |
| 剪沼骸 | 剪一次 | mod `bogged_is_sheared_once`；掉的蘑菇在 jar |
| 洞穴蜘蛛 | 毒随难度 | mod `cave_spider_poison` |
| 自然生成 | 要看得见天 | mod `surface_monsters_need_the_sky` |
| | 细雪里 | mod `only_strays_spawn_in_powder_snow` |
| | 名单认得它们 | jar |
| 外观和掉落 | 画得出来 | client `jar_every_variant_has_a_look`、`converting_mobs_shake` |
| | 掉落 | jar |

规格之外多测的：沼骸和焦骸隔多久射一箭（mod `bogged_and_parched_shoot_slowly`）。

## 源码对照

对过 26.3 的 `Husk`、`Stray`、`Bogged`、`Parched`、`CaveSpider`、`Skeleton`（细雪转化）、`Zombie`（水里转化）、`ConversionType`、`LivingEntity.travelInWater`、`jumpOutOfFluid`、`MoveControl.tick`、`SpawnPlacements`。对不上的写在 `debt.md`。

自查时测出来、改掉的三处引擎问题：水深只看脚那一格，沉底的怪物一过一格就以为快出水了；走直线时没有路点，沉底的顶着岸边走不上来；细雪这类危险方块原来一律不让生成，流浪者有豁免（`stray_immune_to`）。
