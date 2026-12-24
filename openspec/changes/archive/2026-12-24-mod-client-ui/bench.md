# mod-client-ui 性能对照（10.7）

冲刺期间只跑一次、不测波动（`docs/冲刺.md` 临时例外第 3 条）。**这是和记录比，不是同一次开机里交替跑的。**

- 本变更：`a21b10d`（10.5 推上去跑 CI 的那个提交）编的 release，`target\release\client.exe --offscreen --bench 10 --preset 上次 --out <文件>`，
  装全部模组（incontrol、mcwwindows、appleskin、mousetweaks；`run\mods\` 里有窗户和 AppleSkin 的 jar）。2026-12-24 07:57 左右跑。
  跑的时候机器上有别的会话在编译（3 个 cargo、rustc 进程），数字偏慢。
- 记录：`openspec/changes/archive/2026-12-23-mod-registry/bench.md` 5.5 节，`8768739` 编的 release、同样的命令、"分支带窗户"一行
  （5 次的中位数；这一版就是合回 main 的 `aebf0b0`，之后 main 上没有比它更近的同命令记录）。
- 分段 GPU ms 和记录一样量级（这次光影 1.26、地形 0.15；记录 1.21～1.23、0.15～0.16），负载相同。

| 项 | 本变更（1 次） | 记录（`8768739` 带窗户，5 次中位数） | 倍数 |
|---|---|---|---|
| 启动到第一帧 `startup_ms` | 1909.5 | 1442.3 | 1.32 |
| 进世界 `enter_ms` | 45.2 | 37.9 | 1.19 |
| 平均帧（GPU 帧时间平均，ms） | 1.585 | 1.5715 | 1.01 |

另外：CPU 帧时间平均 1.835 ms、p99 7.863 ms，GPU p99 2.221 ms（记录的 p99 是 2.7000）。

三项都没有慢到 1.5 倍，按 tasks.md 10.7 只记数字，不另开 worktree 对照。启动慢的原因没有查（只跑了一次，同时有别的编译在跑；本变更启动时多读一个 AppleSkin jar 也可能有份）；冲刺后的性能验收（见 `debt.md`）要在机器安静时和 main 交替跑。
