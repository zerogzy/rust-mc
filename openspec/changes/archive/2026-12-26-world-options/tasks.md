## 1. 权威一侧

- [x] 1.1 `sim`：`Level::difficulty_locked` 随存档；规则的类别从 `data/gamerules.txt` 第 6 列查
- [x] 1.2 `game`：`world_options.rs`，三种 `Action`，三个只给房主的方法，`Game::world_options()`，`WorldEdits::apply`
- [x] 1.3 场景测试（子代理写）：`crates/game/tests/scenario/world_options.rs`；跑 `cargo test -p sim -p game`；提交

## 2. 界面

- [x] 2.1 `gui/menu/world_opts.rs`：状态、世界选项页、锁的按钮、弹窗、限制页
- [x] 2.2 游戏规则页：搜索、按类别列、按钮和输入框、确认丢弃；改过名的译文
- [x] 2.3 `main.rs` 接线：填现值、应用、规则改动写进聊天栏
- [x] 2.4 场景测试（子代理写）：`crates/client/src/scenario_world_options.rs`；跑 `cargo test -p client`；提交

## 3. 视图和收尾

- [x] 3.1 视图 `commands:options`、`commands:options-rules`、`commands:options-lock` 走真实输入；跑一次看截图
- [x] 3.2 自查一次写 `review.md`（场景对照、对源码、变异检查）；没做的写 `debt.md`
- [x] 3.3 合 main，CI 和本机两半在同一个提交上通过（`f0264936`，CI 运行 51944187278，本机 387 条 0 败）
- [x] 3.4 拿 `merge.lock` 归档、合回、推送、删分支；收尾说明和留言板
