# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11、12 条；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate effortless-mod --strict` 通过。

## 2. 接口

- [x] 2.1 `Cmd::Edit`（`EditCx`、`PlayerItems`）；单元测试在 `sim`，场景在 `game`。
- [x] 2.2 `InteractionKeyMappingTriggered`、`SubmitCustomGeometry`、每刻事件里读世界；`WorldGraphics`、`GuiGraphics` 补的方法、放声音和聊天；场景在 `client`。

## 3. 模组

- [x] 3.1 移动文件（单独一个提交）：权威一侧、客户端、图标和译文挪进 `mods/effortless`。
- [x] 3.2 改成只依赖 `modapi`；引擎去掉动作、历史、按键、设置、界面；登记进 `modlist`，默认不装。
- [x] 3.3 测试跟着走：`game-mods` 里成片放置的三条、`scenario_effortless`、形状和图案的单元测试；视图 `effortless:<build|wheel|settings|pattern|clip>` 照样能用。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`；变异检查挑三处：超过上限的不做、做完要记历史（能撤销）、取消了的点击不挖；用调试客户端看视图；归档。
- [x] 4.2 两半全量和截图跟着成批合回的那一趟，在最上层各跑一次；合回。
