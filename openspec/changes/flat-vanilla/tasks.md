# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate flat-vanilla --strict` 通过。

## 2. 实现

- [ ] 2.1 `crates/world/src/flat.rs`、不列出的预设、自测世界改用 `rmc:thick_flat`；场景测试在 `crates/world/tests/scenario_world_generator.rs`、`crates/client/src/scenario_world_generator.rs`、两份 `scenario_vanilla_spawn.rs`。靠 y = 64 草面的旧测试改用 `rmc:thick_flat`，断言不动。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；截一张超平坦世界的图；合 origin/main，两半全量在同一个提交上通过；归档、合回。
