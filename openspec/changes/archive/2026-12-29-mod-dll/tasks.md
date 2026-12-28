# Tasks

照冲刺的做法：不用审查子代理，自己对照一遍写进 `review.md`。

## 1. 引擎动态库、模组外壳、装模组文件

- [x] 1.1 `crates/engine`、`modapi::plugin`（入口、说明书、编号）、35 个 `mods/<id>/dll`、`rmc_test_ai.dll`；`client`、`server` 和跑分程序连 `engine.dll`；`modtest` 去掉窗户和企鹅。
- [x] 1.2 `modload` 改成从模组文件装，`modlist` 改成只给测试用。场景测试：`modload` 的 `mods_folder`，`server` 的 `dedicated_server`「按目录装」（真的 dll）。验证：`cargo test -p modload -p modlist -p modtest -p jvmbridge`、`cargo test -p server --test scenario -- dedicated_server::`、`cargo check --workspace --all-targets`。
- [x] 1.3 release 能编出全部 dll；热路径小函数写 `#[inline]`。

## 2. CI、发布、文档

- [x] 2.1 `collect-exe.ps1`、`fetch-exe.ps1` 带上 `engine.dll`、标准库的 dll 和全部模组 dll。
- [x] 2.2 README、`docs/总纲/计划.md`、代码注释和提到开关文件的地方。

## 3. 收尾

- [x] 3.1 变异检查，一次一处：不比引擎编号、不比连着的模组的编号、`--mods` 时也看目录、桥跑不了时不写模组文件名。守着的测试要败。
- [x] 3.2 跑分写进 `bench.md`：v0.1.1（`b597095d1`）对本分支，都是 release。`bench_hooks`（波动见 `docs/bench-noise.md`）、客户端 `--bench`、`server_bench`（原定 `crowd_bench`，没跑）。慢过波动的先查，查不掉的问用户。
- [x] 3.3 全量测试：CI 那一半和本机那一半，在同一个提交上（`989ca1f73`，CI 运行 52401091589，本机 434 条）。
- [x] 3.4 端到端，release：客户端模组目录里放 `farmersdelight.dll` 加 `corn_delight.dll`、`trees.dll`、`mcwwindows.dll` 加它的 jar，放和不放各截一张；`ai-play:chase`；专用服务器放一个模组 dll 启动。自己看图。
- [x] 3.5 `review.md`、归档、合回 main。
