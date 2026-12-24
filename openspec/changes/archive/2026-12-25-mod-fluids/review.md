# mod-fluids 自查

照 `docs/冲刺.md` 的临时例外，没派审查子代理，由主代理在收尾时自查一次。没修的记在 `debt.md`。

## 1. 场景对照表

测试文件：S = `crates/sim/tests/scenario_mod_fluids.rs`，P = `crates/sim/tests/scenario_mod_fluids_player.rs`，C = `crates/client/src/scenario_mod_fluids.rs`，B = `crates/sim/tests/fluid_baseline.rs`。场景测试都由没读过实现代码的子代理写。

| 需求 | 场景 | 测试 |
|---|---|---|
| 流体的登记 | 默认值 | S `defaults` |
| 流体的登记 | 源和流动两个 id | S `source_and_flowing_ids` |
| 流体的登记 | 重名报错 | S `duplicate_id_fails` |
| 流体的登记 | 数值不合法报错 | S `bad_numbers_fail` |
| 流体的登记 | 第二个桶报错 | S `second_bucket_fails` |
| 流体的登记 | 原有编号不变 | S `old_ids_unchanged` |
| 模组流体在世界里流 | 流到头会停 | S `flow_stops` |
| 模组流体在世界里流 | 流速 | S `flow_speed` |
| 模组流体在世界里流 | 往坑里流 | S `flows_to_hole` |
| 模组流体在世界里流 | 往下落 | S `falls_down` |
| 模组流体在世界里流 | 源没了会退掉 | S `recedes_without_source` |
| 模组流体在世界里流 | 能成源的生成新的源 | S `new_source_only_when_allowed` |
| 模组流体在世界里流 | 水平方向不顶掉水 | S `sideways_keeps_water` |
| 模组流体在世界里流 | 从上面顶掉水 | S `from_above_replaces_water` |
| 模组流体在世界里流 | 冲掉草 | S `washes_grass_away` |
| 模组流体在世界里流 | 水和岩浆照旧 | B（基准是用改动前的代码算的，`05b47a2`） |
| 桶 | 倒出来 | C `倒出来`，S `bucket_pours` |
| 桶 | 舀回来 | C `舀回来`，S `bucket_scoops` |
| 桶 | 流动的舀不起来 | C `流动的舀不起来`，S `bucket_leaves_flowing` |
| 桶 | 创造模式 | C `创造模式`，S `bucket_creative_keeps_item` |
| 桶 | 不灌进含水方块 | C `不灌进含水方块`，S `bucket_does_not_waterlog` |
| 桶 | 没有桶的流体 | C `没有桶的流体`，S `bucket_on_fluid_without_bucket` |
| 桶 | 发射器 | S `dispenser` |
| 玩家在模组流体里的移动 | 自带的减速 | P `syrup_slows_by_its_own_move` |
| 玩家在模组流体里的移动 | 默认的动不了 | P `glue_holds_the_player` |
| 玩家在模组流体里的移动 | 像水的能游泳 | P `spring_swims_like_water` |
| 玩家在模组流体里的移动 | 不能游泳的 | P `syrup_cannot_be_swum` |
| 玩家在模组流体里的移动 | 被推着走 | P `flowing_spring_pushes_east` |
| 模组流体的画面 | 用登记的贴图和颜色 | C `jar_用登记的贴图和颜色` |
| 模组流体的画面 | 没登记的画成缺失贴图 | C `jar_没登记的画成缺失贴图` |
| 模组流体的画面 | 重复登记报错 | C `重复登记报错` |
| 模组流体的画面 | 网格里分得清 | C `网格里分得清` |
| 模组流体的画面 | 不同流体之间有面 | C `不同流体之间有面` |
| 模组流体的存档 | 存了再读 | C `存了再读`，S `save_and_load_midway` |
| 模组流体的存档 | 旧存档 | C `旧存档`，S `old_save_reads_the_same` |

原有的测试没有改断言，没有加 `#[ignore]`，没有删测试，没有放宽容差。

## 2. 通读改动

- **水和岩浆**：流动、桶、玩家里每个改过的条件和改前逐个对过，都等价。跳跃的条件改写过（浅水里没踩地时上面一支已经往上浮了），同样等价；`fluid_baseline` 把流动结果和玩家轨迹逐刻比过。
- **会不会崩**：没有方块的流体，`Fluid::block` 给空气，倒的时候直接返回倒不出来；一格里碰到的模组流体种类超过 `Soak` 能记的，多出来的跳过；没登记画面、贴图读不出来都用缺失贴图，写警告。
- **存档**：方块状态按名字存，格式没变；旧存档和流到一半的计划刻各有测试。
- **画面**：编号占用的几位只在流体面的 word0 里，避开了 24 位（合并的水面）；水和岩浆的面逐位和没装模组时相同（C `网格里分得清`）。

## 3. 数值抽查

对着 `reference/NeoForge-26.3` 查过：

- `FluidType` 的默认值，水和岩浆的值；
- `BaseFlowingFluid` 的 `slopeFindDistance` 4、`levelDecreasePerBlock` 1、`tickRate` 5；
- `canBeReplacedWith`：只让给从上面落下来的另一种流体；岩浆高到 0.44444445 让给水；
- `travelInFluid` 的顺序：模组的 `move` → 水 → 岩浆；
- 暴击条件（`Player.canCriticalAttack`）用的是 `isInWater`，只认真水，所以 `interact.rs` 那处没改。

## 4. 端到端

自己的四个视图（`fluids:show`、`fluids-play:pour|scoop|walk`）在合 main 之前截过，逐张看过，和规格一致：三种模组流体颜色分明，没登记画面的是紫黑格，隔着玻璃也对；倒出来流三格，舀回来退光；泡在糖浆里 40 刻走约 2 格。合并后的树由规划会话跑了展示清单和这四个视图；跑分没跑。见 `debt.md` 第 14、15 条。
