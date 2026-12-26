照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。

## 1. 服务端

- [x] 1.1 `rust_mc:level_names`（D4）；`wire::Sender` 能把发过的列重新排上（D6）。验证：`cargo test -p protocol -p world`。
- [x] 1.2 `server/src/sync/chunk.rs`：编好的列（D2）、每个玩家（D3）、群系改了（D6）；`Server::send_chunks`、收确认（D1）。验证：`cargo test -p server`。

## 2. 客户端

- [x] 2.1 `client/src/replica/chunk.rs`（D5），`Replica` 挂上，出错时断开。验证：`cargo test -p client`。

## 3. 测试

- [x] 3.1 派子代理照规格写场景测试，全部场景，走真的网络连接。
- [x] 3.2 变异检查：不发积下的改动、没有那一列也发改动、改群系不重发、走远不撤，各自有场景测试失败。写进 `review.md`。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`。
- [ ] 4.2 合 `origin/main`，展示清单 16 个视图，退出码 0、看截图。
- [ ] 4.3 推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
