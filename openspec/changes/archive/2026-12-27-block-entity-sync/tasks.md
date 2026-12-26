照第六波范围「第八次分工」做：不写 design.md，变异检查只做最要紧的 1 处（其余记 `debt.md`），只看 debug 客户端的视图；全量由合车人在 B 车上跑一次。

## 1. 实现

- [x] 1.1 `rust_mc:block_entities`、协议版本加一；`server/src/sync/block_entity.rs`；`Server::send_block_entities`。验证：`cargo test -p protocol -p server`。
- [x] 1.2 `client/src/replica/block_entity.rs`；画面函数、写字的界面、电脑、两种设置界面改读副本。验证：`cargo test -p client`。

## 2. 测试

- [x] 2.1 场景测试 `client/src/scenario_block_entity_sync.rs`、`server/tests/scenario/dedicated_world.rs` 的「告示牌的字」：规格里的全部场景，网络的走真的 QUIC。
- [x] 2.2 变异检查：对不上方块的也给画面看，「方块比数据晚到」应失败。写进 `review.md`。
- [x] 2.3 debug 客户端看带告示牌、家具、机器的视图。

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`debt.md`。
- [x] 3.2 第 (6) 趟进 main 以后合一次 main，单项测试过。
- [x] 3.3 归档，推送，在留言板报头，交给合车人；写收尾说明。
