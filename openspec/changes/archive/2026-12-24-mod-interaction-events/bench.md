# 基准：mod-interaction-events

收尾 10.7：只跑本分支一次，不测波动。main 那边不重跑，用 `openspec/changes/archive/2026-12-24-mod-item-blockentity/bench.md` 里同样命令的数字（本变更开始时日期最新的一份，提交 `8381a49`）。**这是和记录比，不是同一次开机里交替跑的**：记录之后 main 又合进了 mod-client-ui、mod-entities，`run\mods\` 里也多了 AppleSkin、Mouse Tweaks、Waddles 三个 jar，两边差的不只是本分支。

本分支 `b42e1eb`（已合进 main 的 `75992f0`），用 `cargo build --release --workspace` 编（client.exe 09:57）。2026-12-24 10:04 跑，跑之前拿到 `e2e.lock`（跑分），确认本机没有 cargo、rustc、client、bench_hooks 进程，也没有任何 worktree 的 `target\` 下的程序在跑。

## sim 四项（bench_hooks）

命令：`cmd /d /v:on /c start "" /affinity FFF /high /wait /b target\release\bench_hooks.exe <none|empty>`，每项取程序自己跑 5 轮的中位数。

| 项 | 情况 | 本分支 | main（记录） | 倍数 |
|---|---|---|---|---|
| 挖方块（ns/格） | none | 1097 | 1079 | 1.02 |
| | empty | 1118 | 1542 | 0.73 |
| 爆炸（ns/次） | none | 45747 | 46201 | 0.99 |
| | empty | 46014 | 47476 | 0.97 |
| 自然生成（ns/刻） | none | 10466 | 10403 | 1.01 |
| | empty | 10464 | 10613 | 0.99 |
| 随机刻（ns/刻） | none | 114582 | 113737 | 1.01 |
| | empty | 113252 | 113586 | 1.00 |
| census（ns/刻） | none | 147.4 | 144.8 | 1.02 |
| | empty | 147.6 | 145.2 | 1.02 |

- 没有一项到 1.5 倍。本分支在这几条路径上加的只有每个触发点一次 `has` 判断（没人订阅时直接跳过），以及 `Player::hurt` 往一张最多 32 条的表里记账，都不在这几项的热循环里。
- empty 的挖方块比记录快了不少（0.73 倍）。记录那次 1542 本来就比 none 高 45%，当时怀疑跟 vanilla-parity 有关，没有查证；这次 none 和 empty 只差 2%。只跑了一次，不下结论。

## 客户端

命令：`target\release\client.exe --offscreen --bench 10 --preset 上次 --out <临时文件>`，装全部模组（`run\mods\` 里有窗户、Spooky Foods、家具、AppleSkin、Mouse Tweaks、Waddles 六个 jar）。分段 GPU ms：光影 1.23、地形 0.16，和记录的（光影 1.26、地形 0.16）一样，负载可比。

| 项 | 本分支 | main（记录） | 倍数 |
|---|---|---|---|
| 启动到第一帧 startup_ms | 2068.2 | 2221.6 | 0.93 |
| 进世界 enter_ms | 49.9 | 42.6 | 1.17 |
| 平均帧 ms | 1.614 | 1.684 | 0.96 |
| p99 帧时间 ms | 4.283 | 4.634 | 0.92 |

- 没有一项到 1.5 倍，只记数字。进世界多了 7 毫秒，只跑了一次，这次装的模组也比记录多三个，没有另外对照。
