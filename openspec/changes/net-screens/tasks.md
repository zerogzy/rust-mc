# Tasks

照 `docs/冲刺.md`「续期」的放宽做：场景测试由子代理写，功能由主代理写；不派审查子代理，做完自查一次。cargo 走排队脚本。

## 1. 包和服务端

- [ ] 1.1 `rmc:ui_act`、`rmc:open_page`、`rmc:ui_out` 的编解码和上限（D2、D4）
- [ ] 1.1a `ui::fits`：每种 `Do` 认哪种方块、编号上限（D3）
- [ ] 1.2 `action::opened` 打开页面，每人记 `page`（D1）
- [ ] 1.3 检查和结算，和别的动作排一条队（D3）；结果发回去（D4）

## 2. 客户端

- [ ] 2.1 `send_actions` 发 `Action::Ui`；收 `open_sign_editor`、`rmc:open_page` 走 `App::open_block`；收 `rmc:ui_out`
- [ ] 2.2 机器面板的数：量出不一样的，补上（D5）

## 3. 测试

- [ ] 3.1 单项测试：每种动作来回一样，超过上限的读不出来
- [ ] 3.2 场景测试：`crates/client/src/scenario_net_screens.rs`，一个服务器、两个客户端
- [ ] 3.3 `cargo test -p protocol -p sim -p game -p server -p client` 通过，`cargo build --workspace` 通过

## 4. 收尾

- [ ] 4.1 自查：场景对照表、变异检查 1 处；写 `review.md`、`debt.md`
- [ ] 4.2 归档、推送、收尾说明、合并说明、留言板报头，坐下一车
