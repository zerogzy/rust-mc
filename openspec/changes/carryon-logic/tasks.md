# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate carryon-logic --strict` 通过。

## 2. 搬

- [ ] 2.1 接口（D1～D5）。测试：`sim` 的单元测试（快照来回、放一块的成败、拿走蜂箱不惹蜜蜂）。
- [ ] 2.2 `mods/carryon` 接上（D6），引擎去掉写死的。测试：`carryon` 全部；`client` 的 `scenario_carryon*`、`scenario_mod_events`、`scenario_interaction_events`、`scenario_game_*_trace`；`game`、`modapi`、`modtest`、`modlist` 全跑。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；轮到合回时合一次 origin/main，两半全量在同一个提交上通过；截图 `--mods carryon --ui-test interaction-play:carry`；归档、合回。
