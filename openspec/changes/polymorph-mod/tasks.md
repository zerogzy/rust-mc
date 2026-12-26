# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [ ] 1.1 写 proposal、design、specs、tasks，`openspec validate polymorph-mod --strict` 通过，提交。

## 2. 接口

- [ ] 2.1 `modjar` 的自带资源、`modlist::resources`、`hooks::load` 接上；场景测试 `crates/modjar/tests/scenario_bundled_resources.rs`。
- [ ] 2.2 容器界面画完的事件、合成结果、画物品；场景测试 `crates/client/src/scenario_container_render.rs`。

## 3. 搬模组

- [ ] 3.1 `mods/polymorph`，底层去掉按钮、选择条、贴图；`gui/screen.rs` 的测试 `polymorph` 搬成场景测试 `crates/client/src/scenario_polymorph.rs`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`；截图看一次选择条；合 origin/main，两半全量在同一个提交上通过；归档、合回。
