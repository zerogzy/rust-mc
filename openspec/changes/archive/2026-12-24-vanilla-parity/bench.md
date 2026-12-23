# 基准：vanilla-parity

线用 `mod-loading`「不装新模组时不变慢」（design.md D11）。sim 基准一律钉 P 核：`cmd /c start "" /affinity FFF /high /wait /b <exe> <none|empty|ten>`；客户端两边带同一个 `--preset 上次`。跑之前等到没有 cargo、rustc，也没有别的 worktree 下的进程。

## 1. 对照用的 main（任务 1.2，2026-12-24）

`..\rust-mc-wt\main` 分离头指针检出 main `868bf54`（`868bf5426cafe33e5d00463a6d3b102335c135f8`），`run\presets\上次.json`、`shaders\vanilla\` 已在（和主工作区的哈希一样），`run\mods\` 从主工作区复制了窗户 jar。三条命令（在 `..\rust-mc-wt\main` 里跑）：

1. 产品配置：`cargo build --release -p bench_hooks -p client` → `target\release\bench_hooks.exe`（2026-12-24 2:00:48）、`target\release\client.exe`（2:03:19）。两个 exe 另外复制一份到 `%TEMP%\rmc-test-vp-main-prod\`（下面 1.3 要在同一个 target 里编第二份）。
2. cgu1 + fat LTO：`$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='1'; $env:CARGO_PROFILE_RELEASE_LTO='fat'; $env:CARGO_TARGET_DIR="$env:TEMP\rmc-test-vp-main-fat"; cargo build --release -p bench_hooks` → `%TEMP%\rmc-test-vp-main-fat\release\bench_hooks.exe`（2:05:49），留到收尾。

## 2. 波动和判法（任务 1.3，2026-12-24）

归档的 mod-registry `bench.md` 第 5.3、5.4 节只有挖方块是"同一份代码两个 exe"，别的几项是分支对 main，算不出波动。所以在 main 的 worktree 里多编一份只差一个运行时不调用的函数的 exe（`sim` 里加一个 `#[inline(never)]` 函数，`bench_hooks`、`client` 的 `main` 开头看环境变量 `RMC_NOISE_PROBE_NEVER` 才调；改动不提交，编完就还原），产品配置的放 `%TEMP%\rmc-test-vp-main-x2\`。

bench_hooks 交替 7 轮（同一批里还跑了 2.5 的三个 exe），中位数：

| 项 | 情况 | main 原样 | main 多一个函数 | 波动 |
|---|---|---|---|---|
| 挖方块（ns/格） | none | 1084 | 1077 | 0.6% |
| | empty | 1108 | 1093 | 1.4% |
| 爆炸（ns/次） | none | 45356 | 46054 | 1.5% |
| | empty | 45277 | 45993 | 1.6% |
| 自然生成（ns/刻） | none | 10341 | 10575 | 2.3% |
| | empty | 10351 | 10648 | 2.9% |
| 随机刻（ns/刻） | none | 112548 | 113549 | 0.9% |
| | empty | 113098 | 114257 | 1.0% |

判法（线都是 2%，「线不小于波动的两倍用产品配置，否则用 cgu1 + fat LTO」）：挖方块按已记的 3.6%、爆炸 1.6%、自然生成 2.9%、随机刻 1.0%（2.05% > 2%），四项都用 cgu1 + fat LTO 编两边比。

后来为了看 fat 编法自己的波动，又同样多编一个函数编了 fat 的 main（`%TEMP%\rmc-test-vp-main-fat-x2\`），交替 7 轮：爆炸 none 49647 对 49023（1.3%）、empty 49280 对 48410（1.8%）；挖方块 none 1072 对 1078、empty 1107 对 1129（2.0%）；自然生成 none 9569 对 9534、empty 9483 对 9474；随机刻 none 108794 对 108105、empty 108254 对 108435。

## 3. 第 2 组：处理器出错（任务 2.5，`62022fc` 对 main `868bf54`）

本分支两个 exe：产品配置 `%TEMP%\rmc-test-vp-g2-prod\bench_hooks.exe`，cgu1 + fat LTO `%TEMP%\rmc-test-vp-branch-fat\release\bench_hooks.exe`（留给第 6 组当对照）。命令同第 1 节，编之前把工作区里第 3 组还没提交的改动 `git stash` 掉，编的就是 `62022fc`。

第一批（和第 2 节同一批，5 个 exe 交替 7 轮）中位数：

| 项 | 情况 | main fat | 分支 fat | 比 main | （参考）main 产品 | 分支产品 | 比 main |
|---|---|---|---|---|---|---|---|
| 挖方块 | none | 1076 | 1098 | +2.0% | 1084 | 1084 | 0 |
| | empty | 1096 | 1103 | +0.6% | 1108 | 1136 | +2.5% |
| 爆炸 | none | 49416 | 51228 | +3.7% | 45356 | 46294 | +2.1% |
| | empty | 49322 | 51525 | +4.5% | 45277 | 46731 | +3.2% |
| 自然生成 | none | 9564 | 9333 | −2.4% | 10341 | 10620 | +2.7% |
| | empty | 9545 | 9421 | −1.3% | 10351 | 10651 | +2.9% |
| 随机刻 | none | 108882 | 108589 | −0.3% | 112548 | 113268 | +0.6% |
| | empty | 107875 | 108028 | +0.1% | 113098 | 113961 | +0.8% |

按定好的判法（fat 两边比）爆炸超过 2% 的线。两边 fat 又各重跑一批 7 轮：爆炸 none 49472 对 51304（+3.7%）、empty 49554 对 51990（+4.9%），每一轮都是分支慢；挖方块 none 1064 对 1097（+3.1%）、empty 1126 对 1119。

查原因（这一组的提交里，none 情况下爆炸不会调到 `Hooks::fire`，也不写日志，执行的代码和 main 一样；直接跑 exe，输出里也没有日志）：

| 尝试 | 改了什么 | 爆炸 none（main fat / 这次） | 爆炸 empty |
|---|---|---|---|
| 1 | 守卫 `Firing` 和写日志的函数不随事件类型实例化（事件名用函数指针带着） | 49320 / 51651（+4.7%） | 49506 / 51581（+4.2%） |
| 2（定位用，不能采用） | 在 1 的基础上 `fire` 里不放守卫 | 49260 / 50029（+1.6%） | 49685 / 50816（+2.3%） |
| 3 | 在 1 的基础上，正常路径不调 `std::thread::panicking()`，循环走完置 `done` 标志、`Drop` 里看标志 | 49581 / 51301（+3.5%）；同一批的 1：51230（+3.3%） | 49988 / 51349（+2.7%）；同一批的 1：51800（+3.6%） |

结论：三次改动和改前比都在波动以内，看不出哪次有用，按「查原因有上限」停下，收尾报告里报告用户。已经排除的：none 情况下爆炸不执行改过的代码（`Hooks::fire` 只在 `#[inline(never)]` 的 `fire_slow` 和 `Level::fire` 里调，前面都先看 `has`）；不是在写日志；不是守卫按事件类型实例化出的代码量（尝试 1）；不是正常路径上的 `panicking()` 调用（尝试 3）。拿掉守卫（尝试 2）差别降到 fat 自己的波动附近，所以是守卫让派发函数的代码变了、牵动了爆炸热路径的布局；用一个小函数量出来的 fat 波动（1.8%）低估了这种布局变化。代码留在 `62022fc`（和 design D1 一致），三次尝试都没提交。默认建议：记进 `docs/待办.md`，先往下做，收尾的端到端跑分再看一次。自然生成、随机刻、挖方块（empty）不比 main 慢；挖方块 none 第一批 +2.0%、第二批 +3.1%，第 6 组改 `dig` 时一起看。

## 4. 第 6 组：破坏方块事件（任务 6.5，`40f4bb8` 对第 2 组 `62022fc`）

两边都是 cgu1 + fat LTO：第 2 组的 `%TEMP%\rmc-test-vp-branch-fat\release\bench_hooks.exe`；这一组用同样的环境变量（`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`、`CARGO_PROFILE_RELEASE_LTO=fat`、`CARGO_TARGET_DIR=%TEMP%\rmc-test-vp-g6-fat`）`cargo build --release -p bench_hooks`。钉 P 核交替 7 轮（`bench.ps1 -Cases none,empty,ten -Rounds 7`），中位数：

| 情况 | 挖方块（第 2 组 / 这一组） | 爆炸 | 自然生成 | 随机刻 |
|---|---|---|---|---|
| none | 1058 / 1073（+1.4%） | 51419 / 50064（−2.6%） | 9342 / 9294 | 109164 / 109046 |
| empty | 1095 / 1101（+0.5%） | 51439 / 50295（−2.2%） | 9376 / 9204 | 108676 / 109083 |
| ten | 1329 / 1334（+0.4%） | 51333 / 50355（−1.9%） | 9429 / 9381 | 108483 / 109319（+0.8%） |

挖方块三种情况都在 2% 的线内。第 5 轮第 2 组三种情况一起偏高（挖方块 none 1229、empty 1525），第 4 轮这一组 empty 的自然生成、随机刻偏高，都不到翻倍，留在数据里，中位数不受影响。爆炸这一组比第 2 组快约 2%，不是改动的效果（none 不走 `dig`），是布局变化，和第 3 节一起在收尾的端到端跑分再看。

## 5. 客户端波动和第 9 组（任务 1.3、9.6，`88a07b1` 对 main `868bf54`）

三个产品配置的客户端交替 7 轮（`--offscreen --bench 10 --preset 上次`，每轮三个 exe 轮流排先后）：main 原样 `%TEMP%\rmc-test-vp-main-prod\client.exe`、main 多一个函数 `%TEMP%\rmc-test-vp-main-x2\client.exe`、第 9 组 `%TEMP%\rmc-test-vp-g9-prod\client.exe`（`cargo build --release -p client`，04:43:35 编的）。三边的分段 GPU ms 一样（光影 1.22～1.24），负载相同。中位数：

| 项 | main 原样 | main 多一个函数 | 波动 | 第 9 组 | 比 main |
|---|---|---|---|---|---|
| 启动（ms） | 1985 | 1876 | 5.8% | 1844 | −7.1% |
| 进世界（ms） | 44.3 | 46.1 | 4.2% | 55.2 | +24.8% |
| 平均帧（ms） | 1.6545 | 1.6539 | 0.03% | 1.6397 | −0.9% |
| p99 帧时间（ms） | 4.274 | 4.463 | 4.4% | 3.845 | −10% |

单次读数跳得厉害：进世界在 39～87 ms 之间，p99 帧时间在 2.7～7.9 ms 之间。量的时候机器上还有别的会话。冲刺规矩生效以后，fat 对照不做（见 `debt.md`）。

## 6. 收尾对照（任务 10.5，`40f8dff` 对 main `868bf54`，冲刺规矩 3）

只和 main 对照跑一次，有一项慢到 1.5 倍才当场处理，2%、5% 的线验收欠着（`debt.md`）。两边都是产品配置：main 用第 1 节留下的 `%TEMP%\rmc-test-vp-main-prod\`，分支是 `cargo build --release --workspace` 编的（`client.exe` 05:04:20），复制到 `%TEMP%\rmc-test-vp-final\`。跑的时候 `e2e.lock` 写的是「跑分」。

bench_hooks 钉 P 核交替 3 轮，取中位数（main / 分支）：

| 情况 | 挖方块（ns/格） | 爆炸（ns/次） | 自然生成（ns/刻） | 随机刻（ns/刻） |
|---|---|---|---|---|
| none | 1131 / 1102（−2.6%） | 46187 / 45652（−1.2%） | 10450 / 10302 | 114822 / 112900 |
| empty | 1152 / 1157（+0.4%） | 45204 / 45573（+0.8%） | 10376 / 10318 | 114355 / 112509 |
| ten | 1376 / 1397（+1.5%） | 45859 / 47000（+2.5%） | 10489 / 10585 | 115964 / 114269 |

客户端 `--offscreen --bench 10 --preset 上次` 交替 3 轮，取中位数（main / 分支）：启动 2175 / 2224 ms（+2.3%），进世界 55.5 / 64.4 ms（+16%），平均帧 1.906 / 1.939 ms（+1.7%），p99 帧时间 6.30 / 7.51 ms。没有一项到 1.5 倍。

