## 1. 服务端

- [x] 1.1 `Player::remote_tick`、`moved_to`；`game::walk` 收、查、拉回；`body_tick` 分一条路。
- [x] 1.2 场景测试（`crates/game/tests/scenario/player_movement.rs`）：丢了一些、晚到的旧包、穿墙、走得太快、传送。

## 2. 两端

- [x] 2.1 加 `rmc:walk` 包，协议版本加一；`server/src/sync/walk.rs`、`client/src/replica/position.rs`。
- [x] 2.2 场景测试（`crates/client/src/scenario_player_movement.rs`）：走一段两边一样、摔下来、不是数；`remote-world` 的场景测试照旧通过，断言不改。

## 3. 收尾

- [x] 3.1 `protocol`、`sim`、`game`、`server`、`client` 的测试；变异检查一处。
- [x] 3.2 自查，合 main，归档，推分支，在留言板报头。
