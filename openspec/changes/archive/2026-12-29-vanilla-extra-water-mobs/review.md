# 审查记录：vanilla-extra-water-mobs

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/water_mobs.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 水里的生物 | 大小和血 | mod `sizes_and_health` |
| | 鱼在水里游 | mod `fish_swim_and_stay_in` |
| | 离了水 | mod `stranded_fish_flop_and_die` |
| | 掉落 | jar `water_mob_drops` |
| 成群 | 跟着带头的 | mod `schools_follow_their_leader` |
| | 散着的自己凑一群 | mod `loose_fish_join_up` |
| 花色和个头 | 鲑鱼三种个头 | mod `salmon_come_in_three_sizes` |
| | 热带鱼 | mod `tropical_fish_share_a_common_look` |
| 河豚 | 有人靠近就鼓起来 | mod `pufferfish_puff_up_and_sting` |
| | 扎别的生物 | mod `pufferfish_poison_mobs_but_not_fish` |
| 鱿鱼 | 一张一合地游 | mod `squid_pulse_through_the_water` |
| | 挨打就喷墨逃走 | mod `squid_ink_when_hurt` |
| | 离了水 | mod `stranded_squid_do_not_walk` |
| 在哪生成 | 鱼和鱿鱼在海面附近 | mod `fish_spawn_near_the_surface` |
| | 发光鱿鱼在又深又黑的水里 | mod `glow_squid_spawn_deep_in_the_dark` |
| 样子 | 鱼 | client `jar_fish_have_a_look` |
| | 鱿鱼 | client `jar_squid_have_a_look` |
| 存盘 | 存了再读 | mod `looks_survive_a_save` |

## 截图

CI 编的 release 客户端（`a6a7daf5c`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。人站在玻璃水箱里的水中拍；第一遍隔着玻璃从外面拍，太暗，看不清，作废了。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 四条鳕鱼两条鲑鱼 | 24 | 头朝前游，身子和尾巴左右摆；转弯时身子跟着转；鲑鱼大小不一样 |
| 八种花色的热带鱼 | 12 | 方的扁的两种身子，颜色和花纹各不相同 |
| 河豚，旁边没有别的生物 | 4 | 瘪着 |
| 旁边放一只僵尸 | 20 | 一级一级鼓成带刺的圆球，僵尸挨扎变红；挨了僵尸打的河豚变红、弹开 |
| 一大一小两只鱿鱼 | 32 | 腕足一张一合，张开时看得到嘴；身子慢慢转向去的方向 |
| 打鱿鱼一下 | 16 | 变红，从腕足那头喷出一团黑墨，游走，墨散掉 |
| 夜里的发光鱿鱼，旁边一只普通的 | 16 | 发光的自己亮着、冒绿色的星星；普通的一团黑 |
| 打发光鱿鱼一下 | 16 | 当场暗下去，喷出发亮的墨，过几秒重新亮起来 |
| 岸上：鱿鱼、鲑鱼、鳕鱼、热带鱼、河豚 | 20 | 鱼侧躺着一下一下蹦，尾巴在甩；鱿鱼不走 |

## 变异检查

河豚认「吓不着它的」名单时不去掉 `minecraft:` 前缀：`pufferfish_poison_mobs_but_not_fish` 失败，其余 115 条照过。已改回。
