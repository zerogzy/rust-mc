照 `docs/冲刺.md`「续期」和第九次分工做；cargo 命令都经排队脚本。

## 1. 数据

- [x] 1.1 `ChunkStore` 接收方：换地形、记改动、整列在后台比（D2、D3）；`LodStreamer` 换地形。
- [x] 1.2 `wire/far.rs`：远处改动的编解。验证：`cargo test -p world`。

## 2. 两端

- [x] 2.1 两个包，协议版本加一；服务端 `sync/far.rs`（D4）。
- [x] 2.2 客户端 `far.rs`：换地形、说看多远、收改动；`main.rs` 只留调用。验证：`client` 的 `scenario_remote_far`，规格每个场景一条；读 jar 的登记进 `tools/ci/test.ps1`。

## 3. 收尾

- [x] 3.1 变异检查一处（D5），看一次画面，写 `debt.md`。
- [x] 3.2 改到的 crate 跑全部单项测试，`cargo build --workspace`，推分支等 CI。
- [x] 3.3 归档，写合并说明、收尾说明，报头。
