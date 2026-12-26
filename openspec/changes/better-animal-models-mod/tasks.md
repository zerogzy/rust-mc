# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [x] 1.1 写 proposal、design、specs、tasks，`openspec validate better-animal-models-mod --strict` 通过。
- [x] 1.2 七种动物的皮肤挪进模组目录（单独一个提交）。

## 2. 搬

- [ ] 2.1 `导出.py` 生成 `models.txt`；`mods/betteranimalmodels`；引擎去掉这七种的旧画法，鸡笼的鸡走渲染器，零件上限 255。测试：`client` 的 `scenario_better_animal_models`、`scenario_vanilla_animal_models`、`scenario_entity_rendering`、`scenario_waddles`，`modapi`、`modlist`、`world` 全跑。

## 3. 收尾

- [ ] 3.1 自查，写 `review.md`、`debt.md`；截图：装上模组的七种动物，和不装时对照；合 origin/main，两半全量在同一个提交上通过；归档、合回。
