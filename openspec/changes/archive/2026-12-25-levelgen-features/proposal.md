# 提案：levelgen-features

## Why

底层要恢复原版 26.3 的地形（第五波范围）。`crates/levelgen` 已经能算出和原版一样的群系和地表，但地上是光的：没有树、花草、海带、雪。引擎现有的树和花草是给真实地球设计的，以后随那个模组走。先把原版的地物算法搬过来、和原版逐方块核对，后面的变更再接进游戏。

## What Changes

- `crates/levelgen` 新模块 `feature`，不接进游戏，别的 crate 都不依赖它。
- 装饰的框架：群系的地物清单、地物的总次序、每个区块和每个地物的随机种子、`PlacedFeature`。
- 放置修饰器、方块状态提供器、方块谓词、整数和高度提供器：官方 jar 的主世界地表地物用到的全部类型。
- 地物：主世界群系在地表以上用到的全部类型（清单见 design.md）。
- 原版方块表（属性、形状标记）和涉及到的方块的 `canSurvive`、`updateShape`。
- `tools/地物导出`：用官方 jar 自己的代码导出方块表和对照数据，导出的数字进仓库。
- 按群系记装饰一个区块的耗时。

## Capabilities

### New Capabilities

- `levelgen-features`：地物本身，和给一个区块做整套装饰。
- `levelgen-placement`：放置修饰器、提供器、谓词、地物清单和次序、随机数。

### Modified Capabilities

无。

## Impact

- 新增 `crates/levelgen/src/feature/`、`tools/地物导出`；`crates/levelgen/src/lib.rs` 加一行 `pub mod`；`levelgen` 依赖 `structure`（只用它的 NBT 读取）；`tools/ci/test.ps1` 本机清单加读官方 jar 的测试。
- 不改游戏的任何行为。
- 不做：接进游戏；方块名对到引擎方块；只放在地下的地物；下界和末地；读数据包（读取入口能吃任意文件）。
