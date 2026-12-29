| | 用命令摆出来 | mod `commands_set_own_fields` |
| | 客户端看得见 | mod `gear_reaches_the_client` |
# 审查记录：vanilla-extra-mobs

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

测试按注释「能力 / 需求 / 场景」找。sim 是 `crates/sim/tests/scenario/monsters.rs`，mod 是 `mods/vanilla_extra/tests/scenario/vanilla_extra.rs`，jar 是同目录 `vanilla_extra_jar.rs`（读官方 jar，本机跑），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

**monsters**

| 需求 | 场景 | 测试 |
|---|---|---|
| 区域难度 | 待得越久越难 | sim `local_difficulty_grows_with_time_spent` |
| | 只记玩家附近的 | sim `time_spent_counts_near_players_only` |
| | 随存档 | server `inhabited_time_round_trip` |
| 暗处生成 | 夜里在露天生成 | sim `spawns_outside_at_night` |
| | 白天露天不生成 | sim `nothing_outside_by_day` |
| | 有灯不生成 | sim `nothing_near_lamps` |
| | 和平难度不生成 | sim `nothing_when_peaceful` |
| 走远了消失 | 超过 128 格 | sim `gone_beyond_128`；32 格外的随机消失另有 `idle_ones_fade_beyond_32` |
| | 近处的留着 | sim `near_ones_stay` |
| | 刷怪蛋放的一样消失 | sim `egg_mobs_despawn_too` |
| 着火 | 烧到时间 | sim `burns_for_its_time` |
| | 进水就灭 | sim `water_puts_it_out` |
| | 存档读回 | server `mob_fire_and_gear_round_trip` |
| 晒太阳 | 正午露天 | mod `burns_at_noon` |
| | 在屋檐下 | mod `shade_keeps_it_safe` |
| 射箭 | 打中玩家 | sim `arrow_hits_the_player` |
| | 扎在方块里 | sim `arrow_sticks_then_vanishes` |
| | 墙没了 | sim `arrow_falls_when_the_block_goes` |
| 手里的东西 | 穿着的算护甲 | mod `gear_changes_attributes` |
| | 存档读回 | server `mob_fire_and_gear_round_trip` |
| | 被玩家打死才掉 | sim `gear_drops_only_for_players` |

**vanilla-extra**

| 需求 | 场景 | 测试 |
|---|---|---|
| 原版的战利品表 | 表里有引擎没有的物品 | sim `loot::official_table_skips_missing_items`；四张真表 jar `zombie_drops` 等 |
| 开关 | 默认不装、放模组文件 | modload `原版扩展模组默认不装_放了模组文件才装`；注册了什么 mod `registers_vanilla_names` |
| | 名单认得它们 | jar `biome_lists_know_them`；不装时仍是 46：`vanilla_biomes::spawn_lists_equal_the_jar` |
| 盔甲 | 玩家穿一套 | mod `armor_numbers` |
| | 难度越高穿得越多 | mod `harder_means_more_armor` |
| | 合成得出来 | jar `gear_is_craftable` |
| 僵尸 | 追着打玩家 | mod `zombie_chases_and_hits` |
| | 小僵尸 | mod `some_zombies_are_babies` |
| | 掉落 | jar `zombie_drops`、`recent_player_hit_counts` |
| 骷髅 | 射玩家 | mod `skeleton_shoots`；没有弓时 `skeleton_without_bow_fights` |
| | 掉落 | jar `skeleton_drops` |
| 苦力怕 | 靠近就炸 | mod `creeper_explodes` |
| | 走开就停 | mod `creeper_calms_down` |
| | 规则关着不破坏方块 | mod `creeper_respects_mob_griefing` |
| | 躲猫 | mod `creeper_avoids_cats` |
| 蜘蛛 | 夜里打人，白天不打 | mod `spider_fights_only_in_the_dark` |
| | 爬墙 | mod `spider_climbs_walls` |
| | 掉落 | jar `spider_drops` |
| 外观和声音 | 画得出来 | client `jar_every_mob_has_a_look` 等 5 个 |
| | 截图 | 下面「截图」 |
| 存档 | 存了再读 | client `saved_mobs_come_back_the_same` |

规格之外多测的：着火的僵尸点着对方、叫增援（`burning_zombie_ignites_and_calls_for_help`）、打火石和闪电（`creeper_ignites_and_powers_up`）、蜘蛛不怕毒（`spider_ignores_poison`）、苦力怕掉落（`creeper_drops`）。

entity-types「注册到原版的命名空间」「和原有的种类重名」：sim `registers_into_minecraft`、`clashes_with_builtin`；content-registry「指明原版的命名空间」「和原版的物品重名」：同名的两个测试。

## 源码对照

逐段对过 26.3 的 `Zombie`、`AbstractSkeleton`、`Creeper`、`Spider`：Goal 的优先级和参数、属性、`finalizeSpawn`、受伤和打人的重写、存档的键都对得上，对不上的都写进了 `debt.md`。小僵尸不会长大：`ai_step` 里怪物的 `age` 不走。

## 截图

第一次截图查出两处测试没盖到的，都是接口漏的，已修并补了测试：

- 怪物身上的盔甲不画：状态同步只发两只手，四件穿戴没发（渲染的测试直接拿服务端那只画，所以过了）。
- `/summon minecraft:creeper … {powered:1b}` 不带电：命令不碰模组生物自己的字段，`IsBaby` 也不认。

## 变异检查

- 读档不还原着火（`save.rs` 的 `m.fire = d.fire` 去掉）：server `mob_fire_and_gear_round_trip` 失败（0 ≠ 100）。
- 箭的伤害乘 0：sim `arrow_hits_the_player` 失败，别的 15 个照过。


## 动作截图

用户 2026-12-29 要求：会动的连拍几帧逐张看，走玩家平常的那条路，先写原版该是什么样再对。用 `accept:` 视图的 `frames`，单人（服务端在自己的线程上）和专用服务器各拍一遍。

先写下的要求（照 26.3 源码）：

| 场景 | 原版是什么样 |
|---|---|
| 僵尸追人 | 腿交替摆，走多快摆多快；身体朝着走的方向，头离身体不超过 75°；有目标时两臂抬到 120°（`animateZombieArms`，没目标 80°）；挨到人时手往下挥，人掉血 |
| 小僵尸 | 走得比大的快，头大身子小，手臂也前伸 |
| 骷髅射箭 | 举弓瞄着人，约两秒一箭（普通难度 40 刻）；箭从手边出来，箭头朝着飞的方向，插进地里不动 |
| 蜘蛛 | 八条腿轮着动，离 2 到 4 格时跳过来，眼睛发红光 |
| 苦力怕 | 3 格内停下，变胖、一白一白地闪，30 刻炸；没有手臂，四条腿摆 |
| 白天 | 僵尸、骷髅身上有火苗，掉血时发红；戴头盔的不着火 |
| 挨打和死 | 打中发红、被推开；死了侧倒 90°，20 刻后没了，冒烟 |
| 玩家穿盔甲 | 第三人称背面、正面看得见铁盔、钻石胸甲、金护腿、皮靴子 |

看到的（CI 编的 `211edc4df`；单人和专用服务器两条路，每条 11 组；帧数是每条路的）：

| 场景 | 帧数 | 结果 |
|---|---|---|
| 僵尸追人（远、近） | 8 + 12 | 腿交替摆，没有滑步；身体转过来朝着玩家再走；手臂抬着，挨到人时玩家掉血 |
| 大小僵尸和苦力怕一起追 | 24 | 小僵尸的腿在动（步幅 1.00），头大身子小；大的 0.46、苦力怕 0.54 |
| 骷髅射箭 | 16 | 先转身，举弓瞄着人，约两秒掉一次血 |
| 蜘蛛 | 24 | 八条腿轮着动，离近了跳过来，眼睛发红光 |
| 苦力怕 | 24 | 专用服务器那条走到跟前停下，变胖、一白一白地闪，炸了；单人那条前面有「一起追」炸出来的坑，发现玩家后绕着坑走，24 帧里没走到跟前，闪和炸在「一起追」里看到 |
| 白天 | 8 | 没戴头盔的僵尸、骷髅着火，掉血时发红；戴铁头盔的不着火 |
| 挨打、死 | 6 + 6 | 被推开；侧倒、消失 |
| 玩家穿盔甲（自己看） | 2 | 正面、背面都是铁盔、钻石胸甲、金护腿、皮靴子 |
| 另一个玩家看（专用服务器） | 15 | 站着的正面、背面，走过去 12 帧，脱掉头盔和护腿之后：盔甲、手里的剑、名字都对，走路时盔甲跟着腿，脱掉的立刻不见 |

- 动作截图查出单人时远处生物的腿不摆：是「修生物」的变更已经修好的那个问题，合进来以后重拍，两条路都摆。
- 专用服务器那条，拍的人在苦力怕那一段被炸死，后面几组（白天、挨打、死、穿盔甲、另一个玩家）被死亡界面挡住；都单独重拍了：另一个玩家用 `211edc4df`，别的四组用 `c29ca30f3`。上表写的是重拍的。
- 声音没有听；只有测试查事件发没发。
- 走到很远的地方死了的狐狸停在死亡第 1 刻：不在走刻的范围里，是引擎原来就有的。
