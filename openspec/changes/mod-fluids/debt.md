# mod-fluids 欠下的事

冲刺规矩（`docs/冲刺.md`）下没做的，冲刺结束后并进 `docs/待办.md`。

## 没做的功能（design.md 的 Non-Goals）

1. 流体相遇生成方块（`FluidInteractionRegistry`）、流体存取能力、和科技模组储罐打通。现在两种模组流体、模组流体和水碰到时只按 `canBeReplacedWith` 让位，不生成方块。
2. `FluidType` 里登记了但不起作用的：密度、粘度、亮度（方块的亮度由方块属性定，原版也是）、稀有度、`canDrown`、`canExtinguish`、`fallDistanceModifier`、`supportsBoating`、`canHydrate`、寻路类型、滴水石锥。温度只有温差发电机读。
3. 生物、掉落物、船在模组流体里照空气算。
4. 眼睛在模组流体里的雾和屏幕叠加（`IClientFluidTypeExtensions`）。
5. 颜色只能是一个固定值，不能按位置算（`FluidTintSource` 的 `colorInWorld`）；`neoforge:fluid_container` 桶模型。
6. 流体标签、`getStateForPlacement` 按位置改流体。

## 实施中发现的

7. 摔落：NeoForge 里玩家泡在模组流体中按 `fallDistanceModifier` 减摔落距离；这里只有像水的类型（`is_water_like`）清零，别的不减。
8. 地图上模组流体没有按 `tint` 上色。
9. 类型属性全用默认值的流体，玩家脚在里面完全走不动：26.3 的 `travelInFluid` 只处理模组自己的 `move`、水、岩浆三种，三种都不是时没有移动。照搬。
10. 模组桶放在发射器里不倒，当物品吐出来：原版的发射行为按物品登记，NeoForge 也不自动给模组桶登记。照搬。
11. 远景里模组流体的颜色只有网格和材质的测试（`crates/modtest/tests/fluid_far.rs`），没有截图看过。
12. `canPushEntity` 为假时不推、`motionScale` 改推力大小，这两条没有场景测试（三种测试流体都用默认值）。

## 审查和性能

13. 没派审查子代理，没做逐组源码对照，只由主代理自查一次（`review.md`）。冲刺后补一轮统一审查。
14. 性能没有量过，也没有 `bench.md`：用户 2026-12-25 00:52 定了收尾时不跑分，全部变更合完后由规划会话在 main 上统一跑。规格的性能线也没有验收。要留意的是流动（流速、每格降几级改成查表）和玩家每刻的泡水检查（多记模组流体）。
15. 端到端没在最终提交上跑（同一决定）。自己的四个视图在合 mod-recipes-loot 之前的提交（`a482cc7`）上跑过，退出码都是 0，合并后那次只逐张看了 `fluids:show`；四张都看过的是合 main 之前的一次。`fluids:show` 后来改了机位，新机位没截过图。展示清单 16 个视图一次也没跑。
