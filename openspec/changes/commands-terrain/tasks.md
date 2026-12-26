## 1. 找群系

- [x] 1.1 `ChunkGenerator::locate_biome`、`Terrain` 转发，照 `findClosestBiome3d`，按块并行（design.md D6）；`sim/src/commands/cmd/terrain.rs` 接 `/locate biome`。
- [x] 1.2 派子代理写场景测试（「找群系的命令」四个场景）：`crates/sim/tests/scenario_commands_terrain.rs`，登记进本机清单。
- [x] 1.3 单项测试；变异检查。提交。

## 2. 找兴趣点

- [x] 2.1 `Host::column` 和各处转发；兴趣点种类表、标签；`/locate poi`（design.md D7）。
- [x] 2.2 场景测试（四个），另加标签和 jar 核对的一个。提交。（原写的三处变异检查没做：不涉及存档和确定性，见 `review.md`。）

## 3. 改群系

- [x] 3.1 `levelgen::ChunkBiomes` 按格改；生成器的 `edited`、`fill_biomes`、地表群系认它（design.md D1、D2）。
- [x] 3.2 `biomes.json` 的读写和存盘（design.md D3）；`ChunkStore` 的气候缓存、颜色图、小地图跟着刷新（design.md D4）。
- [x] 3.3 `/fillbiome`（design.md D5），`UNDONE` 去掉它。
- [x] 3.4 场景测试：「改群系的命令」五个、「改过的群系影响气候和颜色」两个、「改过的群系存进世界」三个，另补一个已加载区块的气候；变异检查三处。提交。

## 4. 放地物

- [x] 4.1 复用装饰用的 `Region`；`/place feature`（design.md D8）。
- [x] 4.2 场景测试（四个）。提交。（变异检查没做，同 2.2。）

## 5. 模板的镜像

- [x] 5.1 `structure` 的方块状态镜像、坐标镜像；`Dump.java` 导出镜像的哈希（另放 `mirror.txt`，`blocks.txt` 没变）；测试逐个方块核对（design.md D9）。
- [x] 5.2 `/place template` 接上；场景测试「镜像放模板」。提交。（变异检查没做，同 2.2；有逐方块的原版对照。）

## 6. 视图

- [x] 6.1 `commands:terrain`；release 客户端 `--offscreen` 跑，看截图。提交。

## 7. 收尾

- [x] 7.1 `bench.md`：`/locate biome`、`/locate poi` 的耗时。（"找不到"的情形和一列耗时的改前改后没量，原因写在 `bench.md`。）
- [x] 7.2 展示清单 16 个视图照旧通过。
- [x] 7.3 自查，写 `review.md`、`debt.md`、`summary.md`。
- [ ] 7.4 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过；归档、合回。
