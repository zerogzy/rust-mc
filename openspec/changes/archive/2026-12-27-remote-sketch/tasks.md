照 `docs/冲刺.md`「续期」和第九次分工做；cargo 命令都经排队脚本。

## 1. 数据

- [x] 1.1 `world/src/sketch.rs`：一块的做法、编解、`Sketched` 生成器（D1、D2、D5）；`lod.rs` 抽出套改动的函数、加重做一片。验证：`cargo test -p world --lib`。
- [x] 1.2 颜色：`tint_ready`、`tint_texel`，`tint.rs` 和地图问颜色前先问到没到（D1）。

## 2. 两端

- [x] 2.1 两个包，协议版本加一；服务端 `sync/sketch.rs`（D3、D4）。
- [x] 2.2 客户端 `far.rs` 用上它、换成真地形（D6）。验证：`client` 的 `scenario_remote_far`，规格每个场景一条；读 jar 的登记进 `tools/ci/test.ps1`。

## 3. 收尾

- [x] 3.1 变异检查一处（D7），真客户端截一次图，写 `debt.md`。
- [x] 3.2 改到的 crate 跑全部单项测试，`cargo build --workspace`，推分支等 CI。（照 2026-12-27 18:00 的新规则：编译和不读本机文件的由 CI 跑，本机只跑读 jar 的。）
- [x] 3.3 归档，写合并说明、收尾说明，报头。
