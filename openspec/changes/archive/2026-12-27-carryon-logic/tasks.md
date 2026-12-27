# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate carryon-logic --strict` 通过。

## 2. 搬

- [x] 2.1 接口（D1～D5）。测试：`sim` 的单元测试（快照来回、放一块的成败、拿走蜂箱不惹蜜蜂）。
- [x] 2.2 `mods/carryon` 接上（D6），引擎去掉写死的。测试：`carryon` 全部；`client` 的 `scenario_carryon*`、`scenario_mod_events`、`scenario_interaction_events`、`scenario_game_*_trace`；`game`、`modapi`、`modtest`、`modlist` 全跑。

## 3. 收尾

- [x] 3.1 自查，写 `review.md`、`debt.md`；变异检查挑 2～3 处（取消右键后不再走原版那一步、手占着时锁住选中格、放回时带着原来的数据），写明为什么挑它们，`debt.md` 记一句其余没做。
- [x] 3.2 用调试客户端看视图：`--mods carryon --ui-test interaction-play:carry`、`carry:block`；归档，视图写进收尾说明，跟着成批合回。
