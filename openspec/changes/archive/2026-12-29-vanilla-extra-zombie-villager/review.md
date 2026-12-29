# 审查记录：vanilla-extra-zombie-villager

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/zombie_villager.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 僵尸村民 | 和僵尸一样打人 | mod `it_fights_like_a_zombie` |
| | 掉落 | jar `zombie_villager_drops` |
| 衣服和职业 | 照群系穿 | mod `clothes_follow_the_biome` |
| | 职业随便抽、存了再读 | mod `professions_are_random_and_saved` |
| | 用命令摆出来 | mod `commands_dress_it` |
| | 样子 | client `jar_zombie_villagers_wear_their_job` |

## 截图

CI 编的 release 客户端（`a6a7daf5c`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 七种衣服和职业站一排（傍晚） | 4 | 各穿各的衣服，帽子、围裙、腰带对得上职业，手向前平伸 |
| 夜里追人：农夫、小的屠夫、一身铁甲的 | 24 | 三只都朝人走来，腿在摆，脸朝着人；小的跑得快、头大；铁甲四件都在身上；到跟前打人掉血（单人 20 到 14.8，服务器 20 到 17.8） |

## 变异检查

衣服一律给平原的，不看群系：`clothes_follow_the_biome` 失败，其余 115 条照过。已改回。
