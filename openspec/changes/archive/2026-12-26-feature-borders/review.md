# 自查：feature-borders

照 `docs/冲刺.md`「2026-12-25 当天的做法」：不派审查子代理，主代理自查一次。

## 看了什么

- `crates/levelgen/src/feature/`（`world.rs`、`region.rs`、`kinds/mod.rs`、`data.rs`）：成组的记法。
- `crates/world/src/vanilla/decor.rs`：`Lists::build`、`Lists::dropped`、`column_writes`、`Decor::writes`。
- `crates/world/src/vanilla/cache.rs`、`vanilla.rs` 的 `bare`、`bare_many`：缓存的取法。
- 两份场景测试和 `count_overlap`。

## 发现的和处理

1. **变异检查里"树干底不在自己区块里的也判断"没有测试守着**（规格写了"树干底在自己区块里"）。补了 `base_outside_own_chunk_is_never_dropped`，再做这一条变异，它失败。
2. **整片的测试第一次没过，是测试自己设的线不对**：子代理写的 `no_trees_under_earlier_canopies` 把"邻居在树干底那一格写了草、落叶"的树也当成没法查的跳过，森林跳过 98 棵，超过它自己定的一成。跳过的条件收窄成"邻居在这棵树的格子上写了换不掉的方块"以后，森林 803 棵里查了 750、跳过 5，丛林 1907 棵里查了 1466、跳过 65。断言没有放宽。
3. **`count_overlap` 判断"树在不在"的办法改了两次**：只看树干底那一格，丛林里邻居的树正好在那一格写了同一种原木的会看成"还在"（一片 8～14 棵对不上）；改成"过半格子在"，树叶被别的树盖掉大半的又会看成"没了"。最后改成只认别的清单解释不了的格子，对不上的 0 棵，说不清的每片 0～3 棵单列。这是数数程序的毛病，不是游戏里的。
4. **单线程耗时有两遍看着慢了 8%**（森林 2.58 对 2.39 ms）。加计数查了没有多装饰；改前改后的程序轮流各跑 4 遍，四种群系都在 1% 上下。那两遍同一遍里"没有地物"的数也在跳，是机器上别的东西。
5. **树伸过一整个区块时会多要一张清单**：`dropped` 要的邻居可能在列的 3×3 之外（树干底在西邻的西半边、树却伸到了这一列，要伸 9 格以上）。这时现要现算，结果不变，只是这一张没有提前备好。跑分的十种群系 3000 次装饰里一次也没碰到，没有再处理。

6. **本机全量第一次失败（本次引入）**：`crates/game/tests/scenario_vanilla_spawn.rs` 的 `jar_世界出生点和原版对得上`。它的例外表登记了 11 个种子"引擎的出生点和原版差在哪"，改完以后种子 8、123 的出生点和原版一样了，表里的旧值不成立。把这两条例外拿掉（剩 9 条，这两个种子现在要求和原版完全一样），重跑两半。实施时只跑了 `world`、`levelgen` 的测试，没想到 `game` 里有依赖生成结果的对照；记了踩坑记录。

## 变异检查

每次只改一处，改完看 `git diff`，跑 `cargo test -p world --lib --test scenario_vanilla_features vanilla`，再还原（还原后和干净的备份逐字节比过）。

| 改掉什么 | 失败的测试 |
|---|---|
| 不看离边界 8 格 | `far_from_border_does_not_count` |
| 邻居的格子和树干底一样高的不算 | `cover_below_base_does_not_count`、`no_trees_under_earlier_canopies`、`same_as_by_hand` |
| 雪不跟着树 | `snow_and_vines_follow_the_tree` |
| 藤蔓不跟着树 | `snow_and_vines_follow_the_tree`、`same_as_by_hand` |
| 一棵都不去掉 | 八个里六个，加 `no_trees_under_earlier_canopies`、`same_as_by_hand` |
| 前面的邻居里少看西边 | 同上八个 |
| 不挡高度图的方块也算 | `cover_that_does_not_block_does_not_count`、`no_trees_under_earlier_canopies`、`same_as_by_hand` |
| 树干底不在自己区块里的也判断 | `base_outside_own_chunk_is_never_dropped`（补的） |

缓存的两个新取法各有一个单元测试（`peek_never_computes`、`busy_ones_wait_last`），没有做变异。

## 没查的

- 8 个、16 个线程剩下的差距没有再分开量（见 `debt.md`）。
- 远景粗几级的树冠表没有跟着改（范围定的不做）。
- 没有和原版逐棵对：原版的结果取决于区块装饰的先后，没有可以对的"一份"结果；对的是规则（树干底上方有先来的邻居的挡高度图的方块就长不出来），原版源码的依据在 `proposal.md`。
