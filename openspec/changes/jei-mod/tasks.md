# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate jei-mod --strict` 通过。
- [x] 1.2 贴图和文字挪进模组目录（单独一个提交）。

## 2. 搬

- [ ] 2.1 接口：`modapi::client::{overlay,recipe_view}`，画图接口补三个方法。
- [ ] 2.2 `mods/jei`，引擎去掉 `gui/jei`，改问登记的几层。测试：`jei` 全部，`client` 的 `scenario_jei`、`scenario_mod_recipes`、`scenario_mod_resources`、`scenario_content_registry`、`scenario_menu_actions_trace`、`scenario_client_extensions`，`modapi`、`modlist`、`world` 全跑。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；截图：`--mods jei` 的列表、配方窗口、工作台里，和不装时的背包；合 origin/main，两半全量在同一个提交上通过；归档、合回。
