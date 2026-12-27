# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11、12 条；审查记录写进 `review.md`。

## 1. 接口

- [x] 1.1 `origin`、`item_tags`、`dye_color` 挪到引擎自己的文件
- [x] 1.2 按一叠物品选模型和颜色、掉落物不消失（mod-item-models 的场景测试放 `crates/client/src/scenario_mod_item_models.rs`、`crates/game/tests/scenario/`）

## 2. 模组

- [x] 2.1 建 `mods/sophisticatedbackpacks`，移过去内容、规则、每刻的活（移动单独提交）
- [x] 2.2 物品、方块、配方、进出、穿戴
- [x] 2.3 消息、界面、按键、画在身上的
- [x] 2.4 删引擎里的分支、两张表和专门的写法，协议版本加一
- [x] 2.5 加进 `modlist`（默认不装）、README 模块表

## 3. 测试和收尾

- [x] 3.1 现有的背包测试跟着搬到 `mods/sophisticatedbackpacks/tests/`，不删断言；规格的场景各有测试
- [ ] 3.2 变异检查 1 处
- [ ] 3.3 debug 客户端看视图（界面、设置、升级页、放在地上、背在身上）
- [ ] 3.4 自查写 `review.md`、`debt.md`，归档
