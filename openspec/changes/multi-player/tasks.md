照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。叠在 `chunk-replica` 和联机甲的 `game-mods` 上。

## 1. 几个玩家

- [ ] 1.1 `Someone`、编号、进来离开、`as_player`（D1、D2）。验证：`cargo test -p game --lib`。
- [ ] 1.2 一刻分段，`tick_all`（D3）；`survey`、`brief`、提示（D5）。验证：`cargo test -p game`。
- [ ] 1.3 世界里的事按人结算（D4）。验证：`cargo test -p game`。
- [ ] 1.4 睡觉按人数（D6）。验证：`cargo test -p game`。
- [ ] 1.5 打玩家（D7）。验证：`cargo test -p game -p sim`。

## 2. 区块

- [ ] 2.1 `ChunkStore::update_all`（D8）。验证：`cargo test -p world`。

## 3. 测试

- [ ] 3.1 派子代理照规格写场景测试。
- [ ] 3.2 变异检查，写进 `review.md`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`。
- [ ] 4.2 合 `origin/main`，展示清单 16 个视图。
- [ ] 4.3 推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [ ] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
