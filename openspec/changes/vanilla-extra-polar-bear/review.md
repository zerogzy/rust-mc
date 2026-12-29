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
