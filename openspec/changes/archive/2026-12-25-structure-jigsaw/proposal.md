# Proposal

## Why

引擎没有任何结构生成，也没有读 NBT 的代码。用户 2026-12-24 晚定了要做拼图式结构：数据包要支持，改地形和装卸数据包的行为照原版。结构的数据（模板、模板池、处理器）在官方 jar 和数据包里都是现成的，缺的是照原版 26.3 把它们读出来、拼起来的算法。这一步先把算法单独做成一个 crate，对着原版导出的数据核对，不接进游戏；接进游戏等 `levelgen-noise` 和冲刺第三波合回以后另开变更。

## What Changes

- 新 crate `crates/structure`，只依赖通用库，不依赖 `world`、`sim`、`client`，它们现有的行为一个都不变。
- 读结构模板（gzip 的 NBT），26.3 和老数据包两种调色板写法都读。
- 读数据包和官方 jar 里的模板池、处理器列表、结构、结构集、标签；后面的包盖掉前面的。
- 处理器全部 11 种、规则判断全部 10 种、位置判断全部 3 种、方块实体改写全部 4 种。
- 照 `JigsawPlacement` 拼接，照 `StructurePlacement` 选址，照 `Beardifier` 算改地形的密度。
- `tools/结构导出/`：在本机官方 jar 上跑原版代码，导出方块表、片的清单、处理器输出、选址、密度的对照数据。
- 性能只记数字，不设验收线。

不做：接进世界生成；战利品箱的内容、结构里的生物；写死在代码里的 16 种结构；存档；`/locate`；往世界里写方块时的含水蔓延（只给出方块清单和"要不要含水"的标记）。

## Capabilities

### New Capabilities

- `structure-templates`：结构模板的读取、旋转、处理器。
- `structure-jigsaw`：模板池、拼接、选址、改地形的密度、确定性。

### Modified Capabilities

（没有。）

## Impact

- 新增 `crates/structure`、`tools/结构导出/`；根 `Cargo.toml` 的 `crates/*` 已经包含新 crate，`Cargo.lock` 多一个包。
- `tools/ci/test.ps1` 的本机清单加两个读官方 jar 和数据包 jar 的测试文件。
- `README.md` 的 crate 表和 `docs/总纲/计划.md` 的「进度」各加一行。
