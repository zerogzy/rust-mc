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

## 截图

CI 编的 release 客户端（`1234e4498`，弓已经合进来），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 五种站一排 | 6 | 五种各是各的样子，尸壳最高，洞穴蜘蛛最小、眼睛发红光；没有目标时弓垂着；走动的流浪者腿在迈 |
| 近看每一种（正午） | 各 3 | 流浪者的外套、沼骸头上的蘑菇、焦骸的破布都在；尸壳不着火；流浪者晒着着火、发红，打死了冒烟、掉东西 |
| 尸壳正午追人，一只穿铁甲 | 24 | 不着火；手平举，身子对着人，盔甲四件都在 |
| 侧面走路（夜里） | 16 | 腿和步子对得上，不滑 |
| 三种弓箭手射箭 | 各 20 | 看见人才举弓，箭到了掉血、镜头歪；右上角依次是缓慢、中毒、虚弱的图标，中毒时心变黄绿 |
| 洞穴蜘蛛咬人 | 24 | 跳过来咬，中毒 |
| 剪沼骸 | 8 | 剪刀一挥，头上的蘑菇没了，两个蘑菇蹦出来 |
| 发抖和变完 | 10、3 | 尸壳变成僵尸，细雪里的骷髅变成流浪者；抖的幅度只有 1 度多，图上看不出，靠测试 `converting_mobs_shake` |
| 尸壳沉底 | 12 | 在水里慢慢往下沉，不浮上来 |

## 变异检查

`husk.rs` 的 `do_hurt_target` 去掉「空着手」这个条件：`husk_makes_you_hungry` 失败（拿着东西打中也饿 280 刻），`variants` 里其余 14 条照过。已改回。
