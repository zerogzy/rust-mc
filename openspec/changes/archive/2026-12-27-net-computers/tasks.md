# Tasks

照 `docs/冲刺.md`「续期」的放宽做：场景测试由子代理写，功能由主代理写；不派审查子代理，做完自查一次。整组测试走 CI（`change/net-computers-ci`），本机只跑点名测试。

## 1. 实现

- [x] 1.1 家具的电脑：页面和 `Do::Toggle`（D1）
- [x] 1.2 CC 的输入走 `UiAct::Cc`，界面不再拿着 `Host`（D2）
- [x] 1.3 `rmc:open_cc`、`rmc:cc_screen`、`UiAct::ClosePage`，手上的口袋电脑（D2）

## 2. 测试

- [x] 2.1 单项测试：每种动作、屏幕来回一样；不对的读不出来
- [x] 2.2 场景测试：`crates/client/src/scenario_net_computers.rs`，一个服务器、两个客户端
- [x] 2.3 点名测试在本机过，整组测试在 CI 过；单人打开 CC 电脑看一次图

## 3. 收尾

- [x] 3.1 自查：场景对照表、变异检查 1 处；写 `review.md`、`debt.md`
- [x] 3.2 归档、推送、收尾说明、合并说明、留言板报头
