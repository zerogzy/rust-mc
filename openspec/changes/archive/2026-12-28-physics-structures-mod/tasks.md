# 任务

做法照 `docs/冲刺.md` 和 2026-12-28 07:07 的规矩：点名测试、两半 CI 和变异检查都在 CI 上跑；本机那一半、验收和截图视图由合车统一跑。

- [x] 1.1 `crates/phys` 挪到 `mods/physics_structures/phys`，单独一个提交
- [x] 1.2 模组接口 `sub_level`，客户端的 `ships.rs` 改成 `sub_levels.rs`
- [x] 1.3 模组 `physics_structures`、测试视图；`modlist`（默认不装）、README、物理文档
- [x] 2.1 两个能力的场景测试
- [x] 2.2 推 `-ci`，过了再推正式分支
- [x] 2.3 变异检查 1 处（在 CI 上）；视图列进报头的留言
- [x] 2.4 自查写 `review.md`、`debt.md`，归档
