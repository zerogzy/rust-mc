# 自查：commands-terrain

主代理自查一次（`docs/冲刺.md`「临时例外」，不派审查子代理）。2026-12-26。

## 查了什么

对着七个需求和 design.md D1～D9 读了一遍 `sim/src/commands/cmd/terrain.rs`、`world` 的 `vanilla.rs`、`biome_edits.rs`、`vanilla/locate.rs`、`tint.rs`、`chunks.rs`，客户端的存档、颜色图、小地图；生成用的群系（`surface_biome`、`chunk_biomes`）和查询用的（`surface_now`、`biomes_now`）逐个调用处核对过，没有混用。

## 发现并改掉的

1. **规格两处写错**（读原版后改）：`/fillbiome` 的体积是对齐到 4 格以后算的，(0,0,0) 到 (63,63,63) 是 61³ = 226981；橡树在半空中也种得成，原版只看头顶够不够高，"放不成"的场景换成头顶两格是石头。
2. **铁砧的镜像**：逐方块和原版对照时发现，`AnvilBlock` 重写了 `rotate`、没重写 `mirror`，翻过去朝向不变。照搬。其余 1283 个方块第一次就一致。
3. **群系标签是空的时认不出来**：`Biomes::knows` 只看有没有成员，空标签被当成不存在。子代理写测试时发现，加了标签名单。
4. **气候缓存失效没有测试守着**：原来的测试直接问 `Terrain`，不经过 `ChunkStore` 里每列记的气候。补了 `jar_edited_biome_changes_climate_of_loaded_column`。
5. **体积上限**：先写成常量，合 main 的 `commands-rules` 时改成读规则 `max_block_modifications`。

## 变异检查

只在有风险的地方做（确定性、存档），一次一处，各自被测试抓到后还原：

| 改坏的地方 | 失败的测试 |
|---|---|
| 并行找群系时不取最靠前的命中 | `vanilla::locate::tests::same_as_one_by_one` |
| 每列的气候缓存不看群系改过没有 | `jar_edited_biome_changes_climate_of_loaded_column` |
| 装饰地物时用改过的群系 | `edited_biome_keeps_generation` |
| 读档时不把改过的群系装回去 | `jar_edited_biomes_survive_reopen`、`jar_broken_biome_file_is_ignored` |

第一处用真实世界的场景测试抓不到（命中都在先查的那 256 列里，或者整张都没有），守着它的是单元测试。

tasks.md 里 2.2、4.2、5.2 列的其他几处（兴趣点的半径、床头、取最近，地物的加载检查，镜像）没有做变异检查，只有正常的场景测试；镜像另有 1286 个方块的原版对照。

## 改过的旧测试

`scenario_commands_structure.rs` 里"写了镜像报 `command.exception`"的断言去掉了：这次的规格增量把镜像从"没有"改成"有"，换成新场景「镜像放模板」。写错镜像名报 `argument.enum.invalid` 的断言留着。

## 看截图时查过的一处

展示清单里 `3-appleskin-hud` 这次小地图是另一种绿（重跑四遍有三遍也是）。查到是图块还没算好时的底色（`map/tiles.rs` 的 `blank`，2026-12-22 就有）：这个视图第 60 刻就截图，机器忙时后台来不及算。这次加的重烤只在群系改过时才走，超平坦世界走不到。没有改。

## 留着没改的

见 `debt.md`。
