# 自查记录：levelgen-features

没派审查子代理（`docs/冲刺.md`「临时例外」第 2 条），主代理任务做完后自查一次。

## 场景对照表

测试在 `crates/levelgen/tests/` 下，文件简写：jp = `jar_levelgen_placement.rs`，jf = `jar_levelgen_features.rs`，sp = `scenario_levelgen_placement.rs`，sf = `scenario_levelgen_features.rs`。

| 能力 | 场景 | 测试 |
|---|---|---|
| levelgen-features | 各种群系的区块 | jf `every_biome`（80 个区块、3 个种子） |
| | 相邻区块依次装饰 | jf `neighbors_in_order`（3 片 3×3） |
| | 树 | jf `trees` |
| | 花草和其他小块 | jf `plants_and_small` |
| | 水里的 | jf `in_water` |
| | 雪和冰 | jf `snow_and_ice` |
| | 靠边的大树 | sf `big_tree_at_the_edge` |
| | 换线程数和次序 | sf `thread_count_and_order`、`same_seed_same_result` |
| levelgen-placement | 顺序取数 | sp `random_sequence` |
| | 整数和高度提供器 | sp `int_and_height_providers` |
| | 不认识的类型 | sp `unknown_types` |
| | 主世界的总次序 | jp `overworld_order` |
| | 次序成环 | sp `order_cycle` |
| | 每个放置配置给出的位置 | jp `positions` |
| | 官方 jar 全部读得进来 | jp `jar_parses` |
| | 别的命名空间 | sp `other_namespace` |
| | 引用不存在 | sp `missing_reference` |

单元测试：`blocks.rs`（方块表和原版的属性）、`java.rs`（集合次序、三角函数表）、`kinds/mod.rs`（不做的类型）。

实施中测试放宽过一处：`big_tree_at_the_edge` 比较平移后的树时不比树叶的 `distance`。它随集合的遍历次序变，次序又随绝对坐标变，原版也不保证平移后相同；`distance` 对不对由 jf 的对照守着。

## 核对出来、改掉的

| 现象 | 原因 |
|---|---|
| 沼泽的一个 `moss_patch` 有两格内容互换 | 集合只按桶内先后遍历，没做 Java 的红黑树 |
| 下界的植物、火、孢子花 7 个文件多放了 | 没搬这些方块的存活规则 |
| 小垂滴叶少了上半截 | 同上 |
| `blue_ice` 单个放时一次都没放成，等于没核对 | 导出的位置都不贴着浮冰，加了三处水下的位置 |

## 变异检查

每次用 Edit 只改坏一处，先看过没改坏时全部通过。

| 改坏的地方 | 失败的测试 |
|---|---|
| 树的外皮不更新外面的邻居 | `every_biome`、`neighbors_in_order` |
| 不查群系 | `positions`、`every_biome`、`neighbors_in_order` |
| 3×3 以外的写入收到边上 | `big_tree_at_the_edge` |

只做了这三处。各类地物的算法靠和原版逐方块的对照守着，没有逐处改坏。

## 通读

- 坏数据：不认识的类型、缺文件、缺字段、引用成环、次序成环、数值超出范围都返回带文件名的错误。
- 爆栈：总次序用显式的栈，清单再长也不怕。
- 丢数据：不写任何文件，没有接进游戏。
- `Region::new` 的九个区块次序或高度不对时直接崩溃，是调用方写错。
