# 审查记录

## 第 1 组

- 1.2 的新场景没有在实现前先跑出失败：编译检查排队期间 1.3 已经写好，检查的是带实现的代码。留到 2.5 用变异检查证明守得住。
- 1.4 的 `cargo test --workspace --no-run` 用 `cargo check --workspace --all-targets` 代替（通过），整仓编译测试留到 2.5。
- `cargo test -p world -p sim -p modtest`：只有 `scenario_mod_loot` 全失败，是 main 上早就有的注册表初始化先后问题；拣了走刻线的测试修复后 26/26 通过。
