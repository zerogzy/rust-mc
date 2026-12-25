# compat-bridge-4 自查

照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，主代理自己看一遍。2026-12-25 22:10～22:45。

## 看了什么

- `crates/jvmbridge/src/mob.rs` 的副本、进 Java、Goal 三段（前 640 行）逐段读，`render.rs` 读了每帧那一段；本地方法那一半、`spawn.rs` 和 Java 那边这次没有重读，靠测试守着。
- 规格四份的每个场景对到测试：`scenario_compat_bridge_mobs.rs` 21 个、`_mob_render.rs` 10 个、`_mob_spawn.rs` 6 个、`jar_compat_bridge_waddles.rs` 8 个，一个场景一个测试。
- 只装原 jar 的 release 客户端跑八个企鹅视图，逐张看截图。

## 查出来改了的

1. **按住不动的企鹅一只都不画。** `entities:show` 的截图里没有企鹅：那个视图不走刻，Java 副本从没建过，渲染器拿不到副本整只不画。场景测试没拦住，因为测试都先走一刻。改成画的时候建副本（先改规格和 design.md，`1f28ea6e`；再改代码、加测试 `never_ticked_mob_is_drawn`，`094a40e1`）。
2. **两个线程可能各建一个副本。** 上一条改完以后，模拟线程和渲染线程会同时头一次碰同一只。建的全程拿着这只的锁（`c5a318d3`）。
3. **和移植版对照出来的两处**（合进 `24ccd568`、`dc433523`）：`createLivingAttributes` 原先列了引擎起点里没有的属性，改成只列最大生命和移动速度；包着原版 Goal 的壳登记的名字原先是模组的类名，改成里面那条的名字，移植版和走桥的 Goal 清单才一样。

## 变异检查（任务 4.4）

一次改一处，`git diff` 确认，跑 `scenario_compat_bridge_mobs`，改回后再跑一遍全过：

| 去掉的 | 失败的测试 |
|---|---|
| 进 Java 前填值（`state` 全填 0） | 10 个：`copy_sees_engine_values`、`ai_step_once_per_tick`、`navigation_moves_mob`、`pure_goal_jumps`、`save_and_read_back` 等 |
| `super.canUse` 回引擎那条（直接给假） | `overridden_can_use_adds_condition` |
| 出错只写一次（每次都写） | `ai_step_throws`、`can_use_throws` |

## 看了没改的

- `upcall` 的返回值经 `f32` 转一道，副本编号超过 2²⁴ 会不准。编号一只一个、不重用，一次运行要放出一千六百万只才碰得到，没改。
- `engine_goal` 按位置取 Java 给的数，数给少了会越界。数是桥自己的 Java 类给的，个数固定，没加检查。
- Goal 回调期间把引擎的 `GoalCtx` 的裸指针压在线程局部的帧里给本地方法用，和前三步的方块、菜单回调是同一个做法；帧在回调返回时弹掉。
- 其余和原版或规格有出入、只认一部分的，都在 `debt.md`。

## 没做到的

- 规格「每帧」里"建不出来的这一帧不画"只有渲染器出错的测试守着，没有单独造一个"副本建不出来"的场景。
- 声音只对了名字，没有在走桥时实际听。
