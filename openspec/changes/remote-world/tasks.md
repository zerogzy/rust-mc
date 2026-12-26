# Tasks

照 `docs/冲刺.md` 和第八次分工：变异检查 1 处，不另写 design.md，视图用 debug 客户端。场景测试由子代理写。

## 1. 实现

- [ ] 1.1 `world`：只收不生成的 `ChunkStore`（`receives`、`accept`、`set_climate`），`Streamer::receiver`，`Terrain::elsewhere`。
- [ ] 1.2 `game`：`shadow_tick`、`Walk`、`Interact::outbox`；`sim`：`Player::follow`。
- [ ] 1.3 `server`：`sync/position.rs`，专用服务器收上报、发传送，留着 `Round`。
- [ ] 1.4 `client`：`replica/position.rs`，`Controller::join`，进出世界，断开页、暂停菜单。

## 2. 验证

- [ ] 2.1 场景测试：`cargo test -p server --test scenario -- remote_world`；`cargo test -p client --bin client -- remote_world multiplayer`。
- [ ] 2.2 视图：debug 客户端 `--ui-test multiplayer:joined`、`multiplayer:closed`；`net_acceptance quic`、`ws` 里归本变更的几项过，从 `PENDING` 去掉。
- [ ] 2.3 变异检查 1 处；自查 `review.md`、欠账 `debt.md`。
- [ ] 2.4 合一次 main，单项测试过，归档，推，报 B 车。
