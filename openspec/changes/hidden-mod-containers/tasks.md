照第六波范围「第八次分工」做：不写 design.md，变异检查只做最要紧的 1 处；全量由合车人跑一次。没有自己的视图。

## 1. 实现和测试

- [x] 1.1 `BlockEntityType::synced`，没登记的只发有几格。验证：`cargo test -p sim -p server -p modtest`。
- [x] 1.2 场景测试「模组的容器」。验证：`cargo test -p client scenario_block_entity`。
- [x] 1.3 变异检查：没登记的也整份发，「模组的容器」应失败。写进 `review.md`。

## 2. 收尾

- [x] 2.1 自查，写 `review.md`、`debt.md`。
- [x] 2.2 合最新的车头或 main，单项测试过。
- [x] 2.3 归档，推送，报头；写收尾说明。
