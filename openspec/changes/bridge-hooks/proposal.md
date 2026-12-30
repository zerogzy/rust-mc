# 兼容桥接上引擎已有的方法（bridge-hooks）

## Why

模组重写的 Java 方法里，有一批引擎早就有对应的回调，桥却没有接，只在启动日志里写一句"引擎还不会调"。结果真 jar 里看得见毛病：Macaw 的灯没有火苗，火把能悬空放，铁轨桥插了红石火把不给信号、拆掉不还，车库门顶上那几格和阳台栏杆拆了少掉东西。

## What Changes

- 方块：`playerWillDestroy`、`canSurvive`、`canBeReplaced`、`stepOn`、`fallOn`、`animateTick`、`getSignal`、`getDirectSignal`、`isSignalSource`、`useShapeForLightOcclusion` 由引擎在对应的时候调到 Java。
- 物品：`releaseUsing`、`onUseTick`、`getUseDuration`（连同 `startUsingItem`）、`getName`。
- 生物：`finalizeSpawn`、`mobInteract`、`tick`、`customServerAiStep`、`travel`、`getSoundVolume`、`getVoicePitch`、`playStepSound`。
- 事件：`LivingIncomingDamageEvent`、`LivingDamageEvent.Pre`；`LivingDeathEvent` 能取消；同一个模组里 `receiveCanceled` 的监听收得到取消了的事件。
- 没重写的方法照旧不进 JVM。启动日志里"引擎还不会调"的那几句只剩真的没有的。
- 修一个现有的错：桥给 `getAnalogOutputSignal` 用的位和引擎的"重写了 `canSurvive`"是同一位，模组的门、楼梯、栅栏带比较器输出时，引擎会跳过原版的支撑判断。

不做：

- 引擎没有回调的方法（`inventoryTick`、`hurtEnemy`、`mineBlock`、`isFoil`、`skipRendering`、`hurtServer`、`die`、`getBreedOffspring` 等）。逐个写进本目录的 `debt.md`，连同模组拿它做什么，留给以后的引擎变更。
- `entityInside`（带刺的栅栏）：引擎现有的回调只能按 jar 里的标签登记，也不说是哪一格。动不动引擎等规划会话定，定了要做再给这个变更加需求。

## Capabilities

### New Capabilities

- `compat-bridge-hooks`：走桥的方块、物品、生物重写的方法和伤害事件，在引擎里什么时候被调、返回值起什么作用。

### Modified Capabilities

无。

## Impact

- `crates/jvmbridge`：`Commit.java`、`Mobs.java`、`Callbacks.java`、`Events.java`、`Bus.java` 和它们在 Rust 一侧的 `block.rs`、`item.rs`、`mob.rs`、`event.rs`、`context.rs`、`register.rs`；`net/minecraft` 空壳类里相应的方法；测试模组。
- 引擎不加新的回调点。存档、协议不变，没有新依赖。
- 性能：每刻的回调（生物的 `tick`、`travel`、`customServerAiStep`，物品的 `onUseTick`）只在重写了的时候花时间，数字写进本目录的 `bench.md`。
