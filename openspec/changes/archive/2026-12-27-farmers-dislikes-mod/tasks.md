# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」和续期第 11、12 条；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate farmers-dislikes-mod --strict` 通过。
- [x] 1.2 贴图、声音、模型、文字挪进模组目录（单独一个提交）。

## 2. 接口

- [x] 2.1 附件发给客户端（头顶的饥饿值要用）；`AnimalExt`、`Herd`、`Wild::brain`；场景在 `sim`。
- [x] 2.2 `BonemealEvent`、`FarmlandRandomTick`、`ComposterExtract`；场景在 `sim`。

## 3. 模组

- [x] 3.1 方块、物品、菜单、界面、说明。
- [x] 3.2 动物的行为、老鼠麻雀稻草人、头顶的饥饿值、牛肚子下的桶。
- [x] 3.3 引擎去掉这些代码、数据、开关和存档字段；登记进 `modlist`，默认不装；测试跟着走。
- [x] 3.4 联机：牛肚子下的桶改成模组的实体，引擎里 `Class::Shot` 的桶、`Pointed::Pail`、准星读桶那段（`knots-and-pails`）一起搬走；`world-objects-sync` 里桶的场景用 MODIFIED 挪进 `farmers-dislikes`（这条分支接到联机后面时写）。

## 4. 收尾

- [x] 4.1 自查，写 `review.md`、`debt.md`；变异检查挑最要紧的三处；看视图；归档。
- [x] 4.2 两半全量和截图跟着成批合回的那一趟，在最上层各跑一次；合回。
