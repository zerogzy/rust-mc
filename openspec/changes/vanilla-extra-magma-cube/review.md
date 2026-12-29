# 审查记录：vanilla-extra-magma-cube

冲刺期间不派审查子代理，主代理自己对照规格和 26.3 源码审。

## 场景对照表

mod 是 `mods/vanilla_extra/tests/scenario/magma_cube.rs`，jar 是同目录的 `vanilla_extra_jar.rs`（读官方 jar，归本机），client 是 `crates/client/src/scenario_vanilla_extra.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 岩浆怪 | 大小 | mod `size_sets_health_and_armour` |
| | 跳得高 | mod `it_jumps_high_and_slowly` |
| | 裂开 | mod `it_splits_into_magma_cubes` |
| | 摔不伤烧不着 | mod `falls_and_lava_do_nothing` |
| | 在哪生成 | mod `it_spawns_in_any_light` |
| | 掉落 | jar `magma_cube_drops` |
| 岩浆怪碰着就打 | 小的也打人 | mod `small_ones_hurt_too` |
| 样子 | 分开的八片 | client `jar_magma_cubes_have_a_look` |

自查时改掉的三处：注册成不怕火的生物，岩浆照样扣血（引擎只让它不着火）；岩浆膏一个也不掉（掉落表里看青蛙花色的条件不认识，整条作废）；「跳得高」的测试在第一跳的半空量地面，最高点量少了。
