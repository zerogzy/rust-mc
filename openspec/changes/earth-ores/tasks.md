# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate earth-ores --strict` 通过。

## 2. 搬

- [x] 2.1 `ore.rs` 移到 `mods/real_earth/src/`（引擎正用着它，只移动编不过，和改接口放在一个提交里，git 认得出是改名），`BandOres` 接口，规则表改记名字。测试：`real_earth` 的 `--lib`（`ore::tests` 三个跟着搬，哈希不变）、`sim` 的 `scenario -- mod_worldgen::`、`world` 的 `--test integration`。
- [x] 2.2 计划.md 里的路径。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；合 origin/main，两半全量在同一个提交上通过；归档、合回。画面不变，不截图。
