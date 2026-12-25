## 1. 找群系

- [ ] 1.1 `ChunkGenerator::locate_biome`、`Terrain` 转发，照 `findClosestBiome3d`，按块并行（design.md D6）；`sim/src/commands/cmd/terrain.rs` 接 `/locate biome`。
- [ ] 1.2 派子代理写场景测试（「找群系的命令」四个场景）：`crates/sim/tests/scenario_commands_terrain.rs`，登记进本机清单。
- [ ] 1.3 单项测试；变异检查。提交。

## 2. 找兴趣点

- [ ] 2.1 `Host::column` 和各处转发；兴趣点种类表、标签；`/locate poi`（design.md D7）。
- [ ] 2.2 场景测试（四个），另加标签和 jar 核对的一个；变异检查（半径、床头、取最近）。提交。

## 3. 改群系

- [ ] 3.1 `levelgen::ChunkBiomes` 按格改；生成器的 `edited`、`fill_biomes`、地表群系认它（design.md D1、D2）。
- [ ] 3.2 `biomes.json` 的读写和存盘（design.md D3）；`ChunkStore` 的气候缓存、颜色图、小地图跟着刷新（design.md D4）。
- [ ] 3.3 `/fillbiome`（design.md D5），`UNDONE` 去掉它。
- [ ] 3.4 场景测试：「改群系的命令」五个、「改过的群系影响气候和颜色」两个、「改过的群系存进世界」三个；变异检查。提交。

## 4. 放地物

- [ ] 4.1 `Live` 接 `WorldGenLevel`；`/place feature`（design.md D8）。
- [ ] 4.2 场景测试（四个）；变异检查。提交。

## 5. 模板的镜像

- [ ] 5.1 `structure` 的方块状态镜像、坐标镜像；`Dump.java` 导出镜像的哈希，`blocks.txt` 重新导出；测试逐个方块核对（design.md D9）。
- [ ] 5.2 `/place template` 接上；场景测试「镜像放模板」；变异检查。提交。

## 6. 视图

- [ ] 6.1 `commands:terrain`；release 客户端 `--offscreen` 跑，看截图。提交。

## 7. 收尾

- [ ] 7.1 `bench.md`：`/locate biome` 找到和找不到各多久、`/locate poi` 多久；没用过 `/fillbiome` 时一列的耗时改前改后。
- [ ] 7.2 展示清单 16 个视图照旧通过。
- [ ] 7.3 自查，写 `review.md`、`debt.md`、`summary.md`。
- [ ] 7.4 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过；归档、合回。
