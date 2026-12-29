# 审查记录：vanilla-extra-enderman

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/enderman.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 末影人 | 名字和属性 | mod `it_is_registered` |
| | 掉落 | jar `enderman_drops` |
| | 样子 | client `jar_endermen_have_a_look` |
| 盯着它看 | 盯它的眼睛 | mod `staring_makes_it_angry` |
| | 不看它、戴着南瓜头 | mod `it_leaves_you_alone_otherwise` |
| 传送 | 射它 | mod `arrows_never_land` |
| | 淋雨 | mod `water_hurts_it` |
| 搬方块 | 拿起来再放下 | mod `it_carries_blocks_around` |
| | 用命令给它方块 | mod `commands_hand_it_a_block` |
| | 关了 mob_griefing | mod `griefing_off_keeps_the_ground` |

`universal_anger` 抄给生物：sim `world_rules_table::抄给生物的规则和难度对得上`，翻过去、翻回来各查一次。

## 截图

CI 编的 release 客户端（`9eadbc578`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 夜里走路 | 16 | 细长的手脚前后摆，身子朝着走的方向，眼睛发亮，身边有紫色的粒子 |
| 盯着它的眼睛 | 24 | 站住不动，对着人 |
| 盯过再看别处 | 24 | 张着嘴、抖着跑过来，一下打掉 7 点血 |
| 正午挨一下，旁边放一只僵尸 | 12 | 两只都泛红；专用服务器那一遍它当场传送走了 |
| 夜里挨一下 | 10 | 被打退；夜里身上几乎全黑，泛红看不出，26.3 也是先混红再乘光照 |
| 打死 | 8 | 侧着倒下，冒烟，粒子变多 |
| 正午两只，抱着草方块、南瓜（`51bd85420` 拍的） | 12 | 方块斜着抱在身前，两手伸向它，走路、转身时跟着身子走，胳膊不摆，腿照样摆；草方块上面是绿的、侧面是土 |

这段第一次拍时手里是空的：`/summon` 不认 `carriedBlockState`，改好以后重拍的。

## 变异检查

`enderman.rs` 判断有没有盯着它看时去掉「戴着雕刻南瓜」这个条件：`it_leaves_you_alone_otherwise` 失败，其余 115 条照过。已改回。
