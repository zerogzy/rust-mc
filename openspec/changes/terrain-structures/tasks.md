# 任务

场景测试由子代理照规格和接口写，每个只写一个文件；不派审查子代理，做完主代理自查一次写进 `review.md`（`docs/冲刺.md`「临时例外」）。所有 cargo 命令经 `rust-mc-wt\demo\plan\cargo-slot.ps1` 排队，一次只排一条，派子代理时一起交代。跑分先拿 `e2e.lock`（第一行「跑分」），带 `RMC_SLOT_ALL=1`；截图自测第一行写「截图」。每组开始前 `git fetch origin`，main 有新合并就 merge。

改原版世界生成结果的每一组，提交前除了本 crate 的测试，还跑 `cargo test -p game --test scenario_vanilla_spawn`（`docs/lessons.md` 2026-12-26）。

## 1. `structure`：接进去要用的入口

- [x] 1.1 方块表 `tests/data/blocks.txt` 搬进 `src/`（单独提交，只移动），`BlockTable::vanilla()` 用 `include_str!` 读；测试改用它。
- [x] 1.2 读结构的 `step`（必填）；读结构标签 `tags/worldgen/structure`；`StructureData` 记每个结构集、结构来自第几个包；注册表次序照原版（先比路径、再比命名空间）。
- [x] 1.3 `ChunkGeneratorStructureState::new` 的原点可传入；公开 `/locate` 要的选址查询（一个区块格子里的候选区块、`spacing`、`locate_offset`、哪些集放某个结构）；`StructureStart` 带结构 id。
- [x] 1.4 `/place jigsaw` 用的入口（照 `JigsawPlacement.generateJigsaw`）、单个模板带旋转和完整度的放置（照 `StructureTemplate.placeInWorld`，完整度的随机数全程共用一个）。
- [x] 1.5 `cargo test -p structure`（含读本机 jar 的对照）。提交。

## 2. `levelgen`：Beardifier、高度、随机数

- [x] 2.1 `generate_band_with` 加 `beard: Option<&Beardifier>`，逐方块加在最终密度上；段的上下界并上给定的 y 范围。
- [x] 2.2 一列的地面高度（`OCEAN_FLOOR_WG`、`WORLD_SURFACE_WG`，不带 `Beardifier`），和整块生成的高度图逐列相同的单元测试。
- [x] 2.3 装饰用的区块 `FeatureChunk` 可以按格写入 `State`（结构的方块）。
- [x] 2.4 `RandomSource` 的旧式一支改用 `structure::random::LegacyRandom`。
- [x] 2.5 `cargo test -p levelgen`（和原版逐格对照的照旧要过）。提交。

## 3. `world`：起点、两层地形、差别

- [x] 3.1 `GeneratorContext.packs`；`vanilla/structures.rs`：读数据、启用表、`structure::Terrain` 的实现、起点缓存（design.md D3、D9）。
- [x] 3.2 有结构的一层：地形加 `Beardifier`、写进结构的方块、清单、`structures(cx, cz)` 给出差别和生物（design.md D2、D4、D5、D7）；引擎没有的方块、生物、`list` 里的地物计数。
- [x] 3.3 派子代理在 `crates/world/tests/data/structures-pack/` 写测试数据包（照 `crates/structure/tests/data/pack` 和 `tools/结构导出/make_pack.py` 的办法生成模板），内容照规格各场景要的。
- [x] 3.4 派子代理写 `crates/world/tests/scenario_vanilla_structures.rs`（读数据、起点、放进世界、改地形、地物看得见结构、结果确定）。
- [x] 3.5 单项测试 `cargo test -p world --lib --test scenario_vanilla_structures`；变异检查：去掉 `existingStart`、去掉群系筛选、不加 `Beardifier`、后写的片不盖先写的、引擎没有的方块照写，各自有测试失败。
- [x] 3.6 `cargo test -p world`、`cargo test -p game --test scenario_vanilla_spawn`。提交。

## 4. 存档和第一次生成

- [x] 4.1 `Streamer`：一列第一次生成时把差别并进改动（已有的不动）、生物进待取队列；`generated` 的名单里加启用的结构集（design.md D1）。
- [x] 4.2 客户端：建生成器之前收集数据包路径（模组 jar、世界 `datapacks/`）；每帧取走待生成的生物。
- [x] 4.3 派子代理写 `crates/world/tests/scenario_vanilla_structures_save.rs`（去过的地方不变三个场景、生物放一次里 `world` 这一半）。
- [x] 4.4 单项测试、变异检查（不看 `generated` 就并、已有的改动被盖掉，各自失败）。`cargo test -p world -p client --lib`。提交。

## 5. 远景

- [x] 5.1 细的两级，没去过的列用有结构的一层（design.md D6）。
- [x] 5.2 场景测试（并进 `scenario_vanilla_structures.rs`，子代理写）；`cargo test -p world`。提交。

## 6. 命令

- [x] 6.1 `game` 的世界接口加转发；`sim/src/commands/cmd/structure.rs`：`/locate structure`、`/place structure|jigsaw|template`；去掉占位（design.md D8）。
- [x] 6.2 派子代理写 `crates/sim/tests/scenario_commands_structure.rs`。
- [x] 6.3 单项测试；变异检查（`/locate` 不看 `generated`、`/place` 不查加载、深度范围，各自失败）。`cargo test -p sim -p game`。提交。

## 7. 视图

- [x] 7.1 `structure:test`、`structure:katters`（`crates/client/src/structure_view.rs`）；`demo\plan\extra.ps1` 加一组 `structure`（那个文件在 `demo` 里，不进仓库）。
- [x] 7.2 release 客户端 `--offscreen` 跑两个视图，看截图。提交。

## 8. 和原版核对、数字

- [x] 8.1 测试数据包在原版 26.3 里用种子 12345 导出一片的起点和几个区块的方块（`tools/结构导出`），和引擎的比，结果和每一类差别的格数写进 `compare.md`；归不进已知偏差的算缺陷，修。
- [x] 8.2 `bench.md`：没有结构集时一列的耗时（改前改后）、装 Katter's 以后一列多多少、起点缓存占多少内存、第一次读模板多久；Katter's 里引擎没有的方块和生物的清单。
- [x] 8.3 展示清单 16 个视图和 terrain 组视图照旧通过。

## 9. 收尾

- [x] 9.1 自查，写 `review.md`、`debt.md`、`summary.md`（视图怎么跑、数字、和原版不一样的、要用户定的事、缺的方块清单）。
- [ ] 9.2 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`（新的读本机 jar 的测试登记进清单），两半在同一个提交上通过；归档、合回。
