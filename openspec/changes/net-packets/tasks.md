# Tasks

照 `docs/冲刺.md`「2026-12-25 当天的做法」：接口先立，场景测试由子代理照规格写，主代理写实现；自查一次记 `review.md`，性能记一次进 `bench.md`，欠的记 `debt.md`。

场景测试在 `crates/protocol/tests/scenario_protocol_packets.rs`，三条需求都在里面。

## 1. 骨架

- [x] 1.1 `game/mod.rs`（`GamePacket`、`game_packet!`、两个总函数、`samples`）、`types.rs`、`testing.rs`、`login.rs`，其余文件留空壳；`Protocols::game`。验证：`cargo check -p protocol --lib -j 6` 通过。
- [ ] 1.2 派子代理写 `scenario_protocol_packets.rs`。验证：能编译。

## 2. 包

每个文件：照原版源码写结构体和编码，登记，补例子。验证都是 `cargo test -p protocol --lib --test scenario_protocol_packets -j 6`。

- [ ] 2.1 `chunk.rs`、`block.rs`。
- [ ] 2.2 `entity.rs`。
- [ ] 2.3 `player.rs`。
- [ ] 2.4 `inventory.rs`。
- [ ] 2.5 `chat.rs`、`level.rs`、`hud.rs`（标题、地图）。

## 3. 收尾

- [ ] 3.1 `protocol_bench` 里加游戏包的编码解码速度，记 `bench.md`。跑前写 `e2e.lock`，跑完删。
- [ ] 3.2 自查记 `review.md`（开头放场景对照表），`debt.md`（没做的包的清单、不压缩的移动包），`README.md` 不用改。
- [ ] 3.3 合 origin/main；推分支跑 CI；本机 `cargo test -p protocol -j 6`。两半在同一个提交通过。
- [ ] 3.4 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；写 `demo\net-packets收尾说明.md`，留言板一行；补跑一轮客户端 `--bench` 和 main 对照。
