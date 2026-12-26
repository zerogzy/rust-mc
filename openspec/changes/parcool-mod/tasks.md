# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate parcool-mod --strict` 通过，提交。

## 2. 接口

- [x] 2.1 `PlayerExt`、`Registrar::player_extension`，玩家物理改成问它。
- [x] 2.2 `PlayerAnimation`，玩家模型和镜头改成问它；场景测试 `crates/client/src/scenario_player_extension.rs`。

## 3. 搬模组

- [x] 3.1 `mods/parcool`；底层去掉跑酷，按键照原版；场景测试 `mods/parcool/tests/scenario_parcool.rs`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`；截图看动作和体力条；合 origin/main，两半全量在同一个提交上通过；归档、合回。
