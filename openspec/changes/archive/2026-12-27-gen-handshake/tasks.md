照 `docs/冲刺.md`「续期」和第九次分工做；cargo 命令都经排队脚本。

## 1. 指纹

- [x] 1.1 `world/build.rs` 算引擎那一份；`server/src/world/recipe.rs` 算指纹（D1）。验证：`cargo test -p server --lib recipe`。

## 2. 握手

- [x] 2.1 两个包，协议版本加一；服务端按配置发一次，记下谁准备好了。验证：`cargo test -p protocol`、`cargo test -p server`。
- [x] 2.2 `rmc-share-seed`，局域网开放默认给。
- [x] 2.3 客户端 `replica/generator.rs`：核对、后台建地形、回信。验证：`client` 的 `scenario_gen_handshake`，规格每个场景一条。

## 3. 收尾

- [x] 3.1 变异检查一处（D4），写 `debt.md`。
- [x] 3.2 改到的 crate 跑全部单项测试，`cargo build --workspace`，推分支等 CI。
- [x] 3.3 归档，写合并说明、收尾说明，报头。
