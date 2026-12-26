# Tasks

小变更。cargo 命令都经 `cargo-slot.ps1` 排队。场景测试加在 `crates/net/tests/scenario_net_limits.rs`（拥塞控制、压缩）和 `crates/protocol/tests/scenario_protocol_codec.rs`（已经压过的包），由子代理写；现有测试里手拼的 zstd 帧换成手拼的 LZ4 块，断言不动。

- [x] 1 默认 BBR，`net_bench latency --bandwidth`，跑丢包和带宽占满两组数记 `bench.md`（D1）。
- [x] 2 压缩换 `lz4_flex`（D2）。验证：`cargo test -p net -j 6`。
- [x] 3 `precompressed`（D3）。验证：`cargo test -p net -p protocol -j 6`。
- [ ] 4 自查记 `review.md`，`debt.md`；合 origin/main；推分支跑 CI；本机 `cargo test -p net -p protocol -p server -j 6`。两半在同一个提交通过。
- [ ] 5 拿 `merge.lock`，归档，合回 main，推，删分支，放锁；收尾说明，留言板一行（给联机乙：怎么标）。
