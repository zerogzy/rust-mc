# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。场景测试由主代理自己写（用户当天的做法要快，这个变更小）。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate passable-foliage-mod --strict` 通过，提交。

## 2. 接口：按标签去掉碰撞、实体在方块里的回调

- [x] 2.1 `crates/sim/src/entity_inside.rs`、`Registrar::no_collision_blocks`、`modapi` 导出；玩家和生物移动后调用。
- [x] 2.2 场景测试 `crates/sim/tests/scenario_entity_inside.rs`：「每一格一次」「标签不存在」。验证：`cargo test -p sim --lib --test scenario_entity_inside`。

## 3. 树叶改回原版，搬进模组

- [x] 3.1 `mods/passablefoliage`、`modlist` 加一行；底层去掉按 `LeavesBlock` 加标志、`Player::brush`、生物的树叶减速、出生点的树叶特例。
- [x] 3.2 场景测试：`crates/sim/tests/scenario_leaves_vanilla.rs`（没有模组的两个场景）、`crates/game/tests/scenario_vanilla_spawn.rs`（头顶是树叶）、`mods/passablefoliage/tests/scenario_passable_foliage.rs`（模组的全部场景）。验证：点名这三个测试程序，加 `cargo test -p sim -p game`。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`；合 origin/main，两半全量在同一个提交上通过；归档、合回。
