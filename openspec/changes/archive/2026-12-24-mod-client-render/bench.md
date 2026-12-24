# 基准：mod-client-render

收尾 7.7：本分支只跑一次，不测波动。main 那边不重跑，用 `openspec/changes/archive/2026-12-24-mod-interaction-events/bench.md` 里同样命令的数字（本变更收尾时最新的一份，提交 `b42e1eb`）。**这是和记录比，不是同一次开机里交替跑的。**记录那次之后 main 只又合进了 mod-interaction-events 自己；本分支 `run\mods\` 里多一个 Carry On 的 jar。

本分支 `afb9e5a`，用 `cargo build --release --workspace` 编（client.exe 10:28）。2026-12-24 10:50 左右跑，跑之前拿到 `e2e.lock`（跑分），确认本机没有 cargo、rustc 进程。

## sim 四项（bench_hooks）

命令：`cmd /d /v:on /c start "" /affinity FFF /high /wait /b target\release\bench_hooks.exe <none|empty>`，每项取程序自己跑 5 轮的中位数。

| 项 | 情况 | 本分支 | main（记录） | 倍数 |
|---|---|---|---|---|
| 挖方块（ns/格） | none | 1078 | 1097 | 0.98 |
| | empty | 1118 | 1118 | 1.00 |
| 爆炸（ns/次） | none | 45736 | 45747 | 1.00 |
| | empty | 45899 | 46014 | 1.00 |
| 自然生成（ns/刻） | none | 10770 | 10466 | 1.03 |
| | empty | 10481 | 10464 | 1.00 |
| 随机刻（ns/刻） | none | 118381 | 114582 | 1.03 |
| | empty | 112467 | 113252 | 0.99 |
| census（ns/刻） | none | 153.0 | 147.4 | 1.04 |
| | empty | 145.8 | 147.6 | 0.99 |

本变更在 sim 里只加了 `Hooks::has_mod`、删了 `Player.hold`，都不在这几项的热循环里。没有一项到 1.5 倍。

## 客户端

命令：`target\release\client.exe --offscreen --bench 10 --preset 上次 --out <临时文件>`，装全部模组（`run\mods\` 里有窗户、Spooky Foods、家具、AppleSkin、Mouse Tweaks、Waddles、Carry On 七个 jar）。分段 GPU ms：光影 1.23、地形 0.16，和记录的一样，负载可比。

| 项 | 本分支 | main（记录） | 倍数 |
|---|---|---|---|
| 启动到第一帧 startup_ms | 1599.5 | 2068.2 | 0.77 |
| 进世界 enter_ms | 34.6 | 49.9 | 0.69 |
| 平均帧 ms（CPU 帧时间平均） | 1.695 | 1.614 | 1.05 |
| p99 帧时间 ms | 5.468 | 4.283 | 1.28 |

- 没有一项到 1.5 倍，只记数字。
- p99 多了 1.2 毫秒。跑分是在空手、没搬东西的状态下转视角，本变更在这条路径上每帧多的是 Carry On 订阅的画手、姿势、层三个事件的分发（没搬东西时处理器一进去就返回）和渲染状态的现算；只跑了一次，没有另外对照，记进 debt.md 的性能验收那条一起看。
