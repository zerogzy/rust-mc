# 审查记录：vanilla-extra-polar-bear

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/polar_bear.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。「开关」的前两条场景没改，测试照旧。

| 需求 | 场景 | 测试 |
|---|---|---|
| 开关 | 名单认得它们 | jar 里数不认识的种类（25） |
| 北极熊 | 名字和属性 | mod `attributes_and_size` |
| | 掉落 | jar `polar_bear_drops` |
| | 存了再读 | mod `anger_survives_a_save` |
| 护着小熊 | 没有小熊 | mod `alone_it_minds_its_own_business` |
| | 有小熊 | mod `it_guards_its_cub` |
| | 玩家离得远 | mod `it_ignores_players_past_ten_blocks` |
| | 打小熊 | mod `a_hurt_cub_calls_the_grown_ones` |
| | 打大熊 | mod `a_hurt_bear_fights_alone` |
| | 狐狸 | mod `grown_ones_hunt_foxes` |
| 站起来吼 | 站起来又放下 | mod `it_rears_up_and_roars` |
| 刷在哪 | 一群 | mod `the_rest_of_the_group_are_cubs` |
| | 冰上没有别的 | mod `others_do_not_spawn_on_ice` |
| | 冰上 | mod `it_spawns_on_ice_in_frozen_oceans` |
| 北极熊的样子 | 站着和趴着 | client `jar_polar_bears_have_a_look` |

自查时改掉的一处：冻洋的冰上一只也刷不出来，引擎的冰谁都不许站着生成，26.3 单给北极熊开了口子。

## 变异检查

`polar_bear.rs` 里找玩家的目标去掉「八格内有小熊」这个条件：`alone_it_minds_its_own_business` 失败，其余 129 条照过。已改回。

## 截图

CI 编的 release 客户端（`f103e497d`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 正午，大熊带着小熊走动 | 32 | 白的，黑鼻子黑眼睛；小熊约半大、头大；走路四条腿对角摆，头转到一边身子再跟上；小熊跟着大熊 |
| 护着小熊追人 | 40 | 大熊朝人跑过来，脸朝着人，到跟前站起来再拍下去；穿钻石胸甲一下掉 4 点多血，人被打退；小熊跟在后面不打人 |
| 从侧面看大熊打狐狸 | 48 | 走到跟前，前半身竖起来，两只前爪抬着，头还是平的；落下来那一刻狐狸变红；再来一次狐狸死了，它放平 |
| 打小熊 | 12 | 变红，被打退，落地站好 |

第一遍拍错了：小熊写成 `IsBaby:1b`，26.3 的动物看 `Age`，出来的是大熊，也就没有护小熊的；改成 `Age:-24000` 重拍的。
