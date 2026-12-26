# 任务

照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」和 `第六波范围.md`「规矩」。cargo 经排队脚本，一次一条。

## 1. 服务端对象

- [x] 1.1 `crates/server` 加 `level_server.rs`：`Server`、`ServerPlayer`、`embedded`、`receive`（D1）。验证：「单人经内存通道连到服务端对象」的场景通过。
- [x] 1.2 `sync/level.rs`：时间、天气（D4、D5）。验证：`server` 的测试里收包，发的次数和内容对。

## 2. 副本

- [x] 2.1 `client/src/replica/`（D3），`Controller::frame` 按 D2 的先后调。验证：「时间按走速同步」「天气按强度同步」「不晚一刻」的场景通过；整帧逐刻对照（`scenario_game_tick_trace`）和 main 相同。
- [x] 2.2 渲染、环境声、光影包改读副本，守护测试（D6）。验证：故意加一处直接读，测试失败；`client` 全部测试通过。

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`debt.md`；定下的样子和实现有出入的，改留言板上的「接口：」。
- [x] 3.2 展示清单和 `ui`、`bridge`、`bridge2`、`bridge3` 几组跑一遍，另看 `rain`、`thunder` 两个视图的截图。
- [x] 3.3 合 main，CI 和本机全量在同一个提交上通过。
- [x] 3.4 拿 `merge.lock`，归档，合回，推送，删分支。
- [x] 3.5 收尾说明；合回后补一轮客户端 `--bench`，只记自己分支的绝对数字（基线客户端已经没有了，规划会话 12-26 定）。
