# 基准：mod-item-blockentity

收尾 6.7：只跑本分支一次，不测波动。main 那边不重跑，用 `openspec/changes/archive/2026-12-23-mod-registry/bench.md` 里 main 最近一次同样命令的数字（第 5.4、5.5 节，main 是 `..\rust-mc-wt\main` worktree，第 4 节写的提交 `cfc8663`，2026-12-23）。**这是和记录比，不是同一次开机里交替跑的**；记录之后 main 又合进了 vanilla-parity 等变更，两边差的不只是本分支。

本分支：`8381a49`，`cargo build --release --workspace` 编（07:41）。2026-12-24 08:13 跑，跑之前等到本机没有 cargo、rustc、client、bench_hooks 进程，并拿着 `e2e.lock`（跑分）；跑完时也没有编译进程。

## sim 四项（bench_hooks）

命令：`cmd /d /v:on /c start "" /affinity FFF /high /wait /b target\release\bench_hooks.exe <none|empty>`，每项是程序自己 5 轮的中位数。

| 项 | 情况 | 本分支 | main（记录） | 倍数 |
|---|---|---|---|---|
| 挖方块（ns/格） | none | 1079 | 1043 | 1.03 |
| | empty | 1542 | 1060 | 1.45 |
| 爆炸（ns/次） | none | 46201 | 46214 | 1.00 |
| | empty | 47476 | 46127 | 1.03 |
| 自然生成（ns/刻） | none | 10403 | 10475 | 0.99 |
| | empty | 10613 | 10807 | 0.98 |
| 随机刻（ns/刻） | none | 113737 | 114749 | 0.99 |
| | empty | 113586 | 114832 | 0.99 |

另有 census（记录里没有对照）：none 144.8、empty 145.2 ns/刻。

- empty 的挖方块 1.45 倍，没到 1.5 倍，照 `docs/冲刺.md` 只记数字、不另开 worktree 对照。只跑了一次。本分支在挖的路径上只多了 `Edits::set` 里一次 `Kind::Mod` 的比较（不是模组方块时不查类型表），none 的挖方块和记录差 3%；empty（InControl 空规则）多出来的更可能来自记录之后合进 main 的 vanilla-parity（破坏事件的命令改到挖之前执行），没有查证。记进 `debt.md`（Non-Goals 第 15 条）。

## 客户端

命令：`target\release\client.exe --offscreen --bench 10 --preset 上次 --out <临时文件>`，装全部模组（`run\mods\` 里有窗户、Spooky Foods、家具三个 jar，`modlist::ALL` 四个模组）。分段 GPU ms：光影 1.26、地形 0.16，和记录的（光影 1.21～1.23，地形 0.15～0.16）一样，负载可比。

| 项 | 本分支 | main（记录，5 轮中位数） | 倍数 |
|---|---|---|---|
| 启动到第一帧 startup_ms | 2221.6 | 1875.2 | 1.18 |
| 进世界 enter_ms | 42.6 | 32.2 | 1.32 |
| 平均帧 ms | 1.684 | 1.5811 | 1.07 |
| p99 帧时间 ms | 4.634 | 3.2537 | 1.42 |

- 都没到 1.5 倍，只记数字。main 的记录不装 Spooky Foods 和家具；家具 jar 里没移植的资源在启动时多出 1354 条警告、启动多约 3.2 秒（5.5 量的，那次机器忙），这次安静时启动只多了 346 毫秒。p99 只跑了一次，没测波动。
- 这一次视距加上 7 级远景加载完成用了 615 毫秒；6.6 端到端时别的会话在编译，同样的预设加载要 18～81 秒。
