# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate diorama-mod --strict` 通过，提交。

## 2. 接口

- [ ] 2.1 `frame`、`texture`、`edit_box`、`cli` 四个模块，`GuiGraphics`、`Screen` 的新方法，客户端 `modframe.rs`、`gui/{canvas,modgfx}.rs`、`screens.rs`、`uiwire.rs`；场景测试 `crates/client/src/scenario_mod_client_frame.rs`，「编辑」在 `edit_box.rs`。

## 3. 搬模组

- [ ] 3.1 `mods/diorama`，底层去掉 `map/`、五个按键、设置，投影仪的镜像给自己的键；`scenario_earth_map.rs` 和单元测试跟着走，场景测试 `mods/diorama/tests/scenario_diorama.rs`；改 `docs/总纲/计划.md`、README。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`；截图看大地图、小地图；合 origin/main，两半全量在同一个提交上通过；归档、合回。
