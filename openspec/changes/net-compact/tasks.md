照 `docs/冲刺.md`「续期」做；cargo 命令都经排队脚本，一组做完推 `change/net-compact-ci`，过了再推正式分支。

## 1. 先量

- [ ] 1.1 `server` 的 `traffic_bench`：走真 QUIC，量一个人在五种场面下每秒的字节。改前的数写进 design.md。

## 2. 方块实体只发差

- [ ] 2.1 `sync/patch.rs`：两份 JSON 的差。验证：`cargo test -p server --lib patch`。
- [ ] 2.2 `sync/block_entity.rs` 两端各记着线上的样子（D1），协议版本加到 24。验证：`client` 的 `scenario_block_entity_sync`，规格三个场景；`server` 的 `dedicated_world`。

## 3. 移动只发差

- [ ] 3.1 `protocol/src/game/motion.rs`：`rmc:entity_move`（D2）。验证：`cargo test -p protocol --lib motion`，规格两个场景。
- [ ] 3.2 `Track::follow` 和 `Replica` 接上。验证：`scenario_interest_management`、`entity_sync`、`player_sync`。

## 4. 收尾

- [ ] 4.1 再量一次，写进 design.md。变异检查两处：差里漏掉"去掉的键"；`Poses` 收了移动不记。
- [ ] 4.2 推 `-ci` 等 CI；本机跑改动涉及的读本机文件的测试。
- [ ] 4.3 归档，写合并说明、收尾说明，报头。
