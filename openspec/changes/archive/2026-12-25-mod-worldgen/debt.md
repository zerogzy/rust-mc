# mod-worldgen 欠下的事

照三天冲刺的规矩（`docs/冲刺.md`）没做的。冲刺结束后并进 `docs/待办.md`。

## 恢复原版地形时要去掉的临时近似

用户 2026-12-24 定了冲刺之后底层恢复原版 26.3 的地形、真实地球移成模组、数据包也要支持。地物类型的登记、`worldgen/feature/` 和 `placed_feature/` 的读取、`minecraft:ore`、放置修饰器、NeoForge 自带的群系修改器格式照 26.3，留着用。下面这些只为了在现在的地形上能跑，到时候去掉：

- 群系和群系标签对到五个气候带（`world::climate::Band`、`hooks/worldgen.rs` 的 `Overworld`、`bands`）。只写了群系名、或者写了没认的标签的修改器一个带都对不上，写警告、不起作用。
- 原版高度换到现在的地面深度（`worldgen::Depth`）；地面往下超过 127 格的深处和最深处一样（`worldgen/ore.rs` 的 `scatter` 后半段）；太薄的地层按比例少放。
- `remove_features` 删自带的矿靠 `ore.rs` 的 `ROWS`、`rows_of`、`names_of`。
- 随机数是引擎自己的，不和原版逐位一样。

## 不支持的（design.md 的 Non-Goals）

1. `minecraft:ore` 以外的原版地物类型；`count`、`height_range`、`in_square`、`rarity_filter`、`biome` 以外的放置修饰器。
2. 引用原版自己的地物、放置文件（引擎启动时只读模组 jar）：当作找不到，写警告。
3. `neoforge:add_carvers`、`remove_carvers`、`add_spawn_costs`、`remove_spawn_costs`。
4. `HolderSet` 的 `neoforge:any`、`or`、`and`、`not`，和写在修改器里的内联放置。
5. json 里的 `neoforge:conditions` 不求值，文件一律生效。
6. 远景和地图的远处不画模组地物，走近到完整方块的范围才有。
7. 自定义地物读到的是没有矿、没有植被的地形；放出来的方块没有方块实体。
8. 高山表层没有模组的矿（引擎自带的矿有）。
9. 群系带的标签是近似的，只多认 `minecraft:is_overworld`。
10. `add_spawns` 加引擎原有的生物时，一群几只用引擎自己的数值。
11. 模组更新后改了同一个地物的 json：旧区块里没挖过的部分按新的 json 生成（存档只记地物的名字）。
12. 超平坦世界没有地物。
13. 不做结构、自定义群系、改地形形状。

## 实施时记下的

- 26.3 没有 `configured_feature`，jar 里有这个目录的只写警告不读。给 1.21.1 写的 jar 的矿不会出现，要先转成 26.3 的格式。
- 旧存档（没有 `generated.json`）只能认出玩家改过的区块。走到过、没动过的区块没有记录，装上带矿的模组以后会长出新地物。
- 装着"删掉自带矿"的模组时生成的区块，以后把这个模组卸了，没挖过的部分会恢复自带的矿。
- `generated.json` 的版本号比引擎认识的新时，当作坏了处理（写警告、照旧存档的规则重建）。
- 自定义地物给每个目标列重算 9 遍，没有缓存。比较重的地物会拖慢生成，数字见 `bench.md`。
- 群系修改器的 json 读不了时会写两次警告（读地物一次、读生成项一次）。

## 审查和性能

- 没派审查子代理，只有主代理自查一次（`review.md`）。变异检查做了 4 处（每格随机数、地底方块的记录、旧存档、新列的记录），别的场景没做。
- 性能只和 main 对照跑一次（`bench.md`），没按"不装新模组时不变慢"的线逐项判。跑的是 `31ca8c0`，合进 mod-recipes-loot 以后没重跑。

## 端到端没跑的

用户 2026-12-25 00:52 定的，这一次合回放宽：展示视图和跑分等全部合完后，由规划会话在 main 上统一跑。

- 展示清单的 16 个视图没跑。
- `--ui-test worldgen:ore`、`worldgen:pillar`（带 `testmods` 编）合进 mod-recipes-loot 之前跑过，退出码 0，截图看过；合进以后没重跑。跑法：`cargo build --release --workspace --bins --example worldgen_pack --features client/testmods`，`worldgen_pack <空目录>` 拼 jar，环境变量 `RMC_TEST_JARS` 指着它，client 带 `--offscreen --preset 上次 --earth 47.0,8.0 --ui-test worldgen:ore --out <图>`；柱子用 `--earth 23.5,8.0`，别处会被树挡住。
- 不带 `testmods` 特性时这两个视图应报错、退出码 1，只看过代码，没有实际跑。
