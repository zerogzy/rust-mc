照续期的做法：不派审查子代理，自查一轮写进 `review.md`，一处变异检查。每条 cargo 命令经 `cargo-slot.ps1`。

## 1. 帧头

- [x] 1.1 `net/tests/scenario_net_limits.rs`：自己拼帧的辅助函数改成新格式（原有的坏帧一种都不少），加规格里的场景；QUIC 坏帧头和"不占着整帧"放在 `net/src/{quic,ws}.rs` 的单元测试里（要用改过的对端、要看内部的缓冲）。
- [x] 1.2 `net/src/frame.rs`：变长整数的读写，带单元测试（截断、溢出、不是最短、边界值）。
- [x] 1.3 `net/src/quic.rs`：可靠通道的头、客户端的连接号。
- [x] 1.4 `net/src/ws.rs`：一帧多条记录。
- [x] 1.5 `TRANSPORT_VERSION` 4，`PROTOCOL_VERSION`、`HANDSHAKE_VERSION` 34。
- [x] 1.6 `cargo test -p net`、`cargo test -p protocol` 通过；变异检查一处；自查，写 `review.md`。

## 2. 量和收尾

- [x] 2.1 `crowd_bench` 改前改后各量一次（4 人站着，QUIC 和 WebSocket），数字写进提交说明和收尾说明。
- [x] 2.2 合入最新的 main，推 `change/net-frame-slim-ci` 跑 CI。
- [x] 2.3 归档，写收尾说明和合并说明。
- [ ] 2.4 本机跑 `tools/ci/test.ps1 -Local`，过了再报头。归档时还在跑，结果写在收尾说明和合并说明里。
