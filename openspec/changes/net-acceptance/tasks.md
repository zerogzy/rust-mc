# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11、12 条。这个变更本身就是端到端测试，没有另外的场景测试。

- [ ] 1. 客户端的遥控视图 `accept_play.rs`，总控 `net_acceptance.rs`。验证：`cargo test -p client --bin client -- multiplayer`、`cargo test -p server --bin net_acceptance` 能编能过。
- [ ] 2. release 编 `server`、`client`，三轮都跑。验证：单人全过；联机两轮里进来、断线提示、重连、关服、突然没了都过，其余都在 `PENDING` 里。
- [ ] 3. 变异检查：去掉一行还不过的 `PENDING`、给已经过的一项加一行，两次都要以 1 退出。`review.md`、`debt.md`，归档，写收尾说明，留言板报头。
