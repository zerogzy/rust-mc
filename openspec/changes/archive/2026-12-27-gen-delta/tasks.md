照 `docs/冲刺.md`「续期」和第九次分工做；cargo 命令都经排队脚本。

## 1. 编解

- [x] 1.1 `计划.md`「区块同步」改成每列一个哈希、对不上退回整列。
- [x] 1.2 `world/wire/delta.rs`：编改动、还原、哈希（D2）。验证：`cargo test -p world wire`。

## 2. 两端

- [x] 2.1 两个包，协议版本加一。验证：`cargo test -p protocol`。
- [x] 2.2 服务端挑哪些列发改动，对不上时改发整列（D1、D4）。
- [x] 2.3 客户端后台生成、核对、放进世界（D3）。验证：`client` 的 `scenario_gen_delta`，规格每个场景一条；`scenario_chunk_sync` 全过。

## 3. 收尾

- [x] 3.1 变异检查一处（D5），写 `debt.md`；量两个数。
- [x] 3.2 改到的 crate 跑全部单项测试，`cargo build --workspace`，推分支等 CI。
- [x] 3.3 归档，写合并说明、收尾说明，报头。
