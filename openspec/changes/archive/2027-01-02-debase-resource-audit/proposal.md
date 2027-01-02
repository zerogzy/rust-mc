# 资源审查只读实际叠加包，家具许可随模组保存

## Why

审查器在读取已移出的 food.bin 时退出，无法检查当前资源。额外叠加包还依赖写死的来源表。家具资源已在模组内，许可仍留在客户端。

## What Changes

- 默认按 assets 的 EXTRA 读取 tech.bin。保留 AUDIT_DATA、AUDIT_TECH 和 AUDIT_EXTRA，按指定顺序检查额外包，报告列出来源。
- 家具 MIT 许可原样移入 mods/refurbished_furniture。
- Horizon 833aa39ae 无适用移植。这里处理本项目的离线审查输入与许可位置，没有新增原版行为。

## Capabilities

### New Capabilities

- `mod-resource-audit` — 约定静态审查输入、覆盖次序与来源报告。

### Modified Capabilities

无。

## Impact

仅涉及模型比对工具、测试和许可位置。科技包保持原位。不改客户端、存档、协议、模组默认启用状态或运行时加载顺序。
