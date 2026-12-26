## 1. 包和服务端

- [x] 1.1 三个自己的包、协议版本加一；击退记数 `Player::knocked`；单项测试 `cargo test -p protocol -p sim -p game`
- [x] 1.2 `server/src/sync/own.rs`、上行的重生和飞行；场景测试 `server/tests/scenario/player_state.rs`

## 2. 客户端

- [x] 2.1 `client/src/replica/own.rs`，死亡界面和重生改走包；场景测试 `client/src/scenario_player_state.rs`
- [x] 2.2 变异检查一处，其余记 `debt.md`；自查；`cargo build --workspace`

## 3. 接上和交车

- [x] 3.1 `commands-experience`、`entity-sync` 进 main 后合一次 main：接经验和玩家的实体编号
- [x] 3.2 单项测试 `cargo test -p protocol -p sim -p game -p server -p client`；归档；推分支，在留言板报头。全量测试由合车的人跑
