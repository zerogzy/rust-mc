# 任务

做法照 `docs/冲刺.md` 和 2026-12-27 18:00 的规矩：开发时本机增量编译、点名测试；一组好了推 `change/warbornrenewed-mod-ci`，那次 CI 当这一组的全部单项测试。

## 1. 接口

- [x] 1.1 GeckoLib 模型（`mod-geo-models` 两个场景，`crates/client/src/scenario_mod_geo_models.rs`）
- [x] 1.2 护甲属性、换护甲的事件（`mod-armor`，`crates/game/tests/scenario/mod_armor.rs`）
- [x] 1.3 画穿着的东西，人和盔甲架（`crates/client/src/scenario_mod_armor.rs`）
- [x] 1.4 算视野的事件、整屏效果、望远镜的用法

## 2. 模组

- [x] 2.1 `warborn.bin` 拆成文件挪进 `mods/warbornrenewed/assets`（单独提交）
- [x] 2.2 物品、数值、配方、声音、提示文字
- [x] 2.3 穿在身上的画法、夜视仪、望远镜、电子战背包
- [x] 2.4 引擎去掉 WarBorn，草帽、屠宰衣服改用护甲接口的数据；协议版本加一
- [x] 2.5 `modlist`（默认不装）、README 模块表

## 3. 测试和收尾

- [x] 3.1 原来的 WarBorn 测试搬到 `mods/warbornrenewed/tests/`，不删断言；规格的场景各有测试
- [x] 3.2 推 `-ci`，过了再推正式分支；本机跑读本机文件的那几条
- [x] 3.3 变异检查 1 处；debug 客户端看视图（穿一身、盔甲架、三种夜视仪、望远镜）
- [x] 3.4 自查写 `review.md`、`debt.md`，归档
