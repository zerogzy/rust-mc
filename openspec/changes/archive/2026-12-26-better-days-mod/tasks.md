# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate better-days-mod --strict` 通过，提交。

## 2. 接口

- [x] 2.1 `TimeService`、`Registrar::time_service`、`modapi` 导出，`Game` 每刻问它。
- [x] 2.2 场景测试 `crates/game/tests/scenario_time_service.rs`。

## 3. 睡觉改回原版，搬进模组

- [x] 3.1 底层去掉 `SLEEP_SPEED`、“Tempus fugit!”、设置里的昼夜快慢；`mods/betterdays`、`modlist` 加一行。
- [x] 3.2 场景测试：`crates/client/src/scenario_game_authority.rs`、`crates/game/tests/scenario_world_rules_damage.rs` 改成原版的睡觉，`mods/betterdays/tests/scenario_better_days.rs`。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`；合 origin/main，两半全量在同一个提交上通过；归档、合回。
