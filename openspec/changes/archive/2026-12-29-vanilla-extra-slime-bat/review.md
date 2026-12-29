# 审查记录：vanilla-extra-slime-bat

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/slime_bat.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 史莱姆的大小 | 三种大小 | mod `slimes_come_in_three_sizes` |
| | 存了再读 | mod `size_survives_a_save` |
| 史莱姆跳着走 | 追人 | mod `slimes_hop_to_the_player` |
| | 摔下来 | mod `slimes_take_fall_damage` |
| 史莱姆碰着就打 | 大的小的 | mod `only_big_slimes_hurt` |
| | 没有 AI 的 | mod `slimes_without_ai_do_not_hurt` |
| 裂开 | 打死大的 | mod `big_slimes_split` |
| | 打死小的 | mod `small_slimes_just_die` |
| | 掉落 | jar `slime_drops` |
| 史莱姆在哪生成 | 史莱姆区块 | mod `slime_chunks_match_java` |
| | 沼泽和月相 | mod `swamp_slimes_follow_the_moon` |
| 蝙蝠 | 来人就飞 | mod `bats_flee_from_people` |
| | 拆掉方块 | mod `bats_need_a_ceiling` |
| | 飞着 | mod `bats_flutter_about` |
| | 在哪生成 | mod `bats_spawn_in_caves` |
| 样子 | 史莱姆两层、蝙蝠两个姿势 | client `jar_slimes_and_bats_have_a_look` |

自查时改掉的一处：规格原来写「史莱姆不怕摔」，26.3 里只有岩浆怪不怕，史莱姆照样摔伤，规格、实现、测试一起改对。

## 截图

CI 编的 release 客户端（`9eadbc578`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 三种大小站一排（正午） | 4 | 透明的外壳里有绿的芯子和眼睛、嘴；跳起来拉长，落地压扁 |
| 夜里追人 | 40 | 一跳一跳地过来，脸朝着人；大的碰着人掉血，小的不打人 |
| 打死大的 | 16 | 裂成几只中的，中的再裂成小的；小的掉黏液球 |
| 蝙蝠挂着 | 6 | 倒挂在石头底下，翅膀收着 |
| 打它一下 | 16 | 变红，松开飞走，翅膀在扇 |
| 飞着 | 16 | 乱飞，身子朝着去的方向；专用服务器那一遍它飞出了画面，只有头几帧看得到 |

## 变异检查

`slime.rs` 判断碰着打不打人时去掉「有 AI」这个条件：`slimes_without_ai_do_not_hurt` 失败，其余 115 条照过。已改回。
