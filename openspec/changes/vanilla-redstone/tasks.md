## 1. 实施

- [x] 1.1 `sim`：更新队列和通知范围（D1、D2），红石线逐格算（D3），半连接、火把烧断（D5），软更新
- [x] 1.2 `sim`：活塞走方块事件（D4），每刻的次序；`client` 的读档跟着改
- [x] 1.3 `sim`：晚一刻掉的方块（D6）
- [x] 1.4 场景测试 `crates/sim/tests/scenario/vanilla_redstone.rs`，次序的单元测试在 `updates.rs`；改 `machines::pistons` 的断言；跑 `cargo test -p sim`

## 2. 审查

- [x] 2.1 自查一次，写 `review.md`、`debt.md`

## 3. 收尾

- [ ] 3.1 合 origin/main，推分支跑 CI，本机 `tools/ci/test.ps1 -Local`，两半在同一个提交上通过
