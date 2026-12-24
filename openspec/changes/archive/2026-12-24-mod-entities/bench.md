# mod-entities 性能对照（14.7）

冲刺期间只跑一次、不测波动（`docs/冲刺.md` 临时例外）。**这是和记录比，不是同一次开机里交替跑的。**

- 本分支：`b0ce8fd`（合进 mod-client-ui 以后、14.5 推上去跑 CI 的提交），`cargo build --release --workspace` 编（09:18）。2026-12-24 09:30 左右跑，跑之前本机没有 cargo、rustc、client、bench_hooks 进程，拿着 `e2e.lock`（跑分）。
- 记录：`openspec/changes/archive/2026-12-24-mod-item-blockentity/bench.md` 里"本分支"那一列（`8381a49`，同样的命令，当天 08:13 跑）。这是日期最新、sim 四项和客户端都有的一份；它合回 main 之后 main 又合进了 mod-client-ui（`28839f3`），本分支已经合进来了，所以两边差的是 mod-entities 加 mod-client-ui。
- 本分支的模组列表比记录多 appleskin、mousetweaks、waddles 三个（`run\mods\` 里多了 AppleSkin、Mouse Tweaks、Waddles 的 jar）。

## sim 四项（bench_hooks）

命令：`cmd /d /v:on /c start "" /affinity FFF /high /wait /b target\release\bench_hooks.exe <none|empty>`，每项是程序自己 5 轮的中位数。

| 项 | 情况 | 本分支 | 记录（`8381a49`） | 倍数 |
|---|---|---|---|---|
| 挖方块（ns/格） | none | 1055 | 1079 | 0.98 |
| | empty | 1055 | 1542 | 0.68 |
| 爆炸（ns/次） | none | 46413 | 46201 | 1.00 |
| | empty | 45981 | 47476 | 0.97 |
| 自然生成（ns/刻） | none | 10549 | 10403 | 1.01 |
| | empty | 11232 | 10613 | 1.06 |
| 随机刻（ns/刻） | none | 114120 | 113737 | 1.00 |
| | empty | 113775 | 113586 | 1.00 |
| census（ns/刻） | none | 149.2 | 144.8 | 1.03 |
| | empty | 145.1 | 145.2 | 1.00 |

- 自然生成是本变更动过的路径（`locals` 先看装没装生成表、`spawn_group` 多查一次类型表和位置规则）。bench_hooks 不装模组类型，走的是"没装表"的分支；empty 慢 6%、none 慢 1%，只跑了一次，不当结论。
- 记录里 empty 的挖方块 1542 那一次本身偏高（那份 bench.md 写了怀疑和 vanilla-parity 有关、没查证），这次 1055 和 none 一样。

## 客户端

命令：`target\release\client.exe --offscreen --bench 10 --preset 上次 --out <临时文件>`。分段 GPU ms：光影 1.23、地形 0.15（记录：光影 1.26、地形 0.16），负载可比。

| 项 | 本分支 | 记录（`8381a49`） | 倍数 |
|---|---|---|---|
| 启动到第一帧 startup_ms | 1564.3 | 2221.6 | 0.70 |
| 进世界 enter_ms | 39.2 | 42.6 | 0.92 |
| 平均帧 ms（CPU 帧时间平均） | 1.574 | 1.684 | 0.93 |
| p99 帧时间 ms | 2.935 | 4.634 | 0.63 |

另外：GPU 帧时间平均 1.547 ms、p99 1.893 ms；视距加 7 级远景加载完成 724 ms。

没有一项慢到 1.5 倍，照 tasks.md 14.7 只记数字、不另开 worktree 对照。跑分场景没有专门放企鹅（自然生成有没有刷出企鹅没查），这几项不能算量过了模组生物的绘制开销；冲刺后的性能验收（`debt.md` Non-Goals 第 20 条）要在机器安静时和 main 交替跑，并加一个放着企鹅的场景。
