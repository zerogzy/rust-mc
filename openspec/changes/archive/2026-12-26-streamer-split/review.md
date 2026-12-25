# streamer-split 自查

照 `docs/冲刺.md`「临时例外」第 2 条：不派审查子代理，任务做完后主代理自查一次。

## 拆之前留的底

`crates/world/tests/streamer_trace.rs`：同一串操作（视距 6 加载 → 地面上挖、放火把和玻璃、压着列的边改 → 一口 48 格的竖井 → 一次改 100 格 → 改了又改回 → 藏两格、放回一格 → 中心挪到 (5,-3)、改一格、视距 6→4→6、回到 (0,0)），每一步等到网格做完且 400 毫秒没有新东西出来。走完以后把 12 样东西各算一个哈希：改动、要存的区域、生成过的列、方块（19×19 列逐格，加会长的区段、屋顶）、查到的光照、窗口里的光照、渲染端的网格（按收到的事件累出来的）、渲染端的光照、做好的列、地表变化、地图要重画的列、物理要更新的区段。

- 拆之前（`9883b554`，对照程序里取字段的写法是 `s.events`、`s.dirty_regions` 这些，别的一样）跑了三遍，24 行（超平坦、原版地形带地物各 12 行）三遍一致。
- 拆之后（`c81b93e4`）24 行和留的底逐行相同。

拆之前的 24 行：

```
超平坦 改动 1af0049d4e3d5747 129
超平坦 要存的区域 7c79c242edff1a05 4
超平坦 生成过的列 a55ccd8b52a7bfc5 0
超平坦 方块 ea69e1cc0dceab7a 236
超平坦 查到的光照 aa238e72efe299c1 0
超平坦 窗口里的光照 71a1adf6952c448b 170
超平坦 渲染端的网格 763a4615b238e819 334
超平坦 渲染端的光照 8bf53aea623bd8f7 171
超平坦 做好的列 faa48e5563759c27 166
超平坦 地表变化 3f75775cf6ba5e59 83
超平坦 地图要重画的列 a10cf250584e1f03 11
超平坦 物理要更新的区段 7a76c0a36bd701ce 18
原版 改动 a7caa9502b500dd5 129
原版 要存的区域 7c79c242edff1a05 4
原版 生成过的列 a55ccd8b52a7bfc5 0
原版 方块 e076260df0740e44 236
原版 查到的光照 e33df5c46a4ac48b 0
原版 窗口里的光照 0e31a3559e971e82 170
原版 渲染端的网格 a5af6d15c2ce0c36 442
原版 渲染端的光照 27c9339d0f2194e3 171
原版 做好的列 faa48e5563759c27 166
原版 地表变化 d2543339e6076c41 83
原版 地图要重画的列 a10cf250584e1f03 11
原版 物理要更新的区段 134351848bc7f3ec 17
```

"生成过的列"是 0：对照程序没有交给它地物名单（开世界时 `session.rs` 才交），所以不记；这一样由 `client` 的 `scenario_mod_worldgen_save` 守着。

## 存档逐字节不变

没有做"基线和分支各存一个世界、比区域文件"的端到端对照：基线客户端的存档目录在别的会话的 worktree 里，不能往那里写。依据是三条：

- 存档写的是改动表、要存的区域、生成过的列，这三样拆之前之后的哈希一样（上一节）。
- 写盘的代码（`save.rs` 的后台线程、区域文件的格式）一行没动，只有 `submit`、`poll` 的参数从 `Streamer` 换成 `ChunkStore`。
- `client` 里经 `Save::submit` 真写盘再读回的场景测试（`scenario_content_registry`、`scenario_mod_worldgen_save`、`scenario_game_authority_save`、`scenario_earth_mod` 等）断言没改，全部通过。

## 场景对照表

`crates/world/tests/scenario_chunk_store.rs`，13 个，全部通过；超平坦，CI 上也跑。

| 需求 | 场景 | 测试 |
|---|---|---|
| 区块数据那一半单独能用 | 只建数据那一半 | `store_alone_reads_edits_and_records` |
| | 改回原样不留改动 | `edit_back_to_original_leaves_no_edit` |
| | 出了范围的列卸掉 | `far_columns_unload_but_edits_stay` |
| 数据那一半把变化放进队列 | 列到了 | `queue_has_one_load_per_column` |
| | 改了方块 | `queue_has_one_blocks_per_real_change` |
| | 列卸了 | `queue_has_unload_for_each_loaded_column` |
| 网格那一半只靠队列 | 另一份网格和原来的一样 | `second_mesher_gets_same_meshes` |
| | 改方块当场重建 | `edit_remeshes_at_once` |
| | 卸载传到渲染端 | `unload_reaches_renderer` |
| | 没有列外壳也能改 | `mesher_edits_without_column_shell` |
| 光照只算一遍、不靠网格 | 没有网格也有光照 | `lights_work_without_mesher` |
| | 单人只算一遍 | `single_player_lights_computed_once` |
| | 窗口外不算 | `no_light_outside_window` |

测试是子代理照规格写的。它第一遍跑出 1 个失败：「只建数据那一半」断言"(0,0) 记在生成过的列里"。原因是规格漏了前提：`Generated` 要先拿到现在的地物名单才记（拆之前就这样，开世界时 `session.rs` 交给它）。改的是规格（WHEN 里写明先交名单）和测试里对应的一行，实现和断言没动。

没有削弱已有测试：`client`、`world`、`game`、`sim` 已有测试的断言一处没改，只有 `streamer_trace.rs` 是新的。

## 变异检查

一次一处，用 Edit 改、`git diff --stat` 确认生效、跑 `scenario_chunk_store`、换回：

| 去掉的 | 失败的测试 |
|---|---|
| `Mesher` 收到 `Unload` 不发 `Event::Unload` | `unload_reaches_renderer` |
| `Lights` 收到 `Blocks` 不标脏、不重算 | `lights_work_without_mesher`（火把那一格的方块光） |
| `ChunkStore` 改回原样时仍把这一格留在改动表里 | `edit_back_to_original_leaves_no_edit` |

## 通读 `git diff origin/main...HEAD`

找会崩或卡死的、会坏存档或丢数据的、展示时看得出来的。

- **第一次 `update` 之前改方块**：中心的初值是 `i32::MIN`，`in_light_window` 里的减法在 debug 下会溢出。拆之前就有（`set_blocks` 里同样算），现在三处都会算到，改成了 `wrapping_sub`，结果是"不在窗口里"。
- **只放矿、没有格子真的变**（往已经是这个方块的格子上再放一次，而旁边第一次被挖开）：拆之前邻居的数据悄悄变了、不重建网格。拆之后网格那一半有自己的一份，不告诉它就会一直留着没放矿的旧数据，下次重建那个区段时矿画成石头。所以这种情况也出一条 `Change::Blocks`（格子表为空、序号不加），网格那一半只换数据、不重建，和原来一样。规格补了这一句。
- **网格那一半多留一份 `Arc<Column>`**：和数据那一半是同一个 `Arc`，内存不多占；改方块时数据那一半要多复制一次列的外壳和被改的区段，量了是 0.3 微秒（改一格共 46 微秒，见 `bench.md`）。
- **强制加载的远处的列**：网格那一半也会收到、留一份引用，不做网格（不在视距里）。拆之前它们也在同一张表里。
- **没人调 `relay()` 的路径**：`Streamer` 上会让数据那一半出变化的方法只有 `update`、`set_block(s)`、`set_view`、`set_forced`，四个都转手。直接调 `streamer.store.set_block` 也不会丢：变化留在队列里，下一帧 `update` 转走，只是网格晚一帧。`client` 里没有这样调的。
- 没有查出要返工的。

和拆之前不一样、但结果不变的三处（任务什么时候派）记在 `debt.md`。

## 视图

展示清单 16 个视图在分支上全部退出码 0、有截图，逐张看过，内容正常。`6-carry-play`、`7-penguin-egg`、`7-penguin-show` 的小地图第一轮全是或有一块是空白底色（`tiles.rs` 的 `blank`，图块还没烤出来）。当时别的会话在编 release，这几个视图用了 24 秒。同样三个视图用基线（main `fd8c169`）跑一遍、分支再跑两遍，图块都烤好了，分支这两遍各 8～14 秒：是机器忙，不是这次改的。

## 单项测试

`world`、`client`、`game`、`sim` 四个 crate 的 82 个测试程序全部通过（`client` 680 条）；`cargo check --workspace --all-targets` 通过。
