## 1. 判断和材质

- [x] 1.1 `world`：按类的表，`far_visible` 查它，`vanilla/far.rs` 的 `seen` 改用 `far_visible`（D1）
- [x] 1.2 `world`、`assets`：外观表加 `roofs`，烘焙时填（D2）
- [x] 1.3 `world`：远景网格用它（D3）
- [x] 1.4 场景测试「一列最高的方块」（world）、「远景网格」「每种都有材质」（assets，读 jar，登记进 `tools/ci/test.ps1`）；结构测试里"画得出来"的口径跟着规格改
- [x] 1.5 变异检查：去掉"含水的不算"、去掉"算挡住邻居"；`cargo test -p world -p assets`，提交

## 2. 视图

- [x] 2.1 视图 `roofs`（D4），release 截图，自己看图
- [x] 2.2 `structure:test` 和 `terrain:forest` 各跑一次，看远处没有变坏

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`summary.md`
- [ ] 3.2 全量测试：成批合回（`docs/冲刺.md` 续期第 11 条），两半在最上层 far-switch 上跑一次。测过以后分支不再加提交，所以这里不打勾，结果写在合回 main 的合并说明里
- [x] 3.3 归档；合回 main、推送、删分支由最上层一起做
