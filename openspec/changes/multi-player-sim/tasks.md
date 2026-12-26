照 `docs/冲刺.md`「续期」「2026-12-25 当天的做法」「临时例外」做；cargo 命令都经排队脚本。

## 1. 生物

- [ ] 1.1 改之前量一次 `bench_hooks`，记进 `bench.md`。（改前、改后的程序都编好留着了，机器空出来一起跑，合回后补。）
- [x] 1.2 玩家编号、`Env::who`、`Mobs::tick_all`、挑玩家（D1～D4）、`Out` 写明是谁（D6）、牵绳认人（D7）、掉落照动手的人。验证：`cargo test -p sim`。
- [x] 1.3 `EntityRef`、`GoalCtx` 和找玩家的几个 Goal（D5）。验证：`scenario_mod_entity_ai`、`scenario_entity_goals`。

## 2. 世界

- [x] 2.1 `Level::tick_all`（D8）；`Body::id`、爆炸、铁砧、烟花、瓶子、倒树（D9）。`game`、`client` 跟着改。验证：`cargo check --workspace --all-targets`，`cargo test -p sim -p game`。

## 3. 测试

- [x] 3.1 派子代理写 `crates/sim/tests/scenario_multi_player.rs`（规格的全部场景）。验证：全部通过。
- [x] 3.2 变异检查：挑玩家只看最近的、收走只看第一个玩家、重叠的区块走两遍、爆炸只算第一个玩家，各自有场景测试失败。写进 `review.md`。

## 4. 收尾

- [ ] 4.1 改之后再量 `bench_hooks`（和 1.1 一起补）；自查，写 `review.md`、`debt.md`（已写）。
- [x] 4.2 展示清单 16 个视图跑一遍，退出码 0、看截图。
- [x] 4.3 合 `origin/main`，推分支跑 CI，本机跑 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过。
- [x] 4.4 拿 `merge.lock`，归档，合回 main，推送，删分支；写收尾说明，留言板写一行。
- [ ] 4.5 合回以后客户端跑一轮，写进 `bench.md`。现在没有 main 的基线客户端（留言板 12-26 10:20 的公告），只记自己分支的绝对数字。
