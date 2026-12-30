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

## 截图

CI 编的 release 客户端（`51bd85420`，含本变更），默认选项，`--preset 上次`，单人（服务端自己一条线程）和专用服务器各拍一遍，每一帧都看过。

| 画面 | 帧 | 照原版该看到什么，看到没有 |
|---|---|---|
| 三种大小站一排，黄昏 | 4 | 黑色带红纹的方块，眼睛上红下黄、在暗处也亮；大小 4、2、1 差一倍 |
| 夜里追人 | 48 | 跳一下歇很久，朝着人跳；起跳时八片分开、看得到缝，落地压平、冒火苗；拍完时还没碰到人，碰着打人靠测试 |
| 正午打死大的 | 16 | 泛红、压扁，冒烟，裂出几只小的，各自跳开 |
| 岩浆池，旁边一只僵尸 | 12 | 岩浆怪在里面跳出跳进，不泛红、不着火；僵尸泛红掉血 |

岩浆池里还看到一件和本变更无关的：僵尸在岩浆里着的火每一刻又被灭掉，上岸以后不接着烧（26.3 接着烧 15 秒）。引擎把岩浆也当成水来灭火，main 上的代码一样，记进 `docs/待办.md`。

## 变异检查

跳的间隔去掉四倍：第一遍 116 条照过，没有测试守着它。`it_jumps_high_and_slowly` 改成量落地后等了多久，再做一遍，它失败（落地 46 刻又跳），`magma_cube` 里其余 5 条照过。已改回。
