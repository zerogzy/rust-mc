# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11 条（成批合回）；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate curios-mod --strict` 通过。

## 2. 接口

- [x] 2.1 `player_slots`、`slot_items`、`SlotTable`，`Inventory.extra`，存档、死亡、清空、地图更新改走它。测试：`game` 的 `extra_slots`（登记重复、别的模组加东西、死亡、格号越界），`client` 的 `save` 单元。
- [x] 2.2 `side_panel`、`Screens::open_side_panel`、`LocalPlayer` 和 `GuiGraphics` 补的几个。测试：`modapi`、`modtest`。

## 3. 搬

- [x] 3.1 `mods/curios`，引擎去掉写死的格子和界面；枪、背包、WarBorn 按 id 找格子。测试：`curios` 全部，`client` 的 `scenario_menu_actions_trace`、`scenario_player_skin`、`gui::screen`、`options`、`save`，`game`、`modlist`、`world` 全跑。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`；变异检查挑 2～3 处（格子放得进什么、存档按 id 认、死亡掉落），写明挑了哪几处、为什么，`debt.md` 记一句其余没做。
- [ ] 4.2 用调试客户端看自己的视图：`--mods curios,pointblank --ui-test curio:<gui|creative|hud|back|wings>`，和不装时的 `survival`；归档，视图写进收尾说明，跟着成批合回。
