# 已知缺口

- **超平坦世界没有村庄**：原版默认的超平坦（`world_preset/flat.json`）带 `minecraft:villages` 和 `minecraft:strongholds`。`crates/world/src/flat.rs` 还没有结构，要另开一个变更。
- **`/place structure` 和 `/place jigsaw` 不放地物片**：干草堆、树这些没有，计数（design.md D3）。
- **模板的处理器看不到前面地物片写的方块**：地物片和模板照先后写（design.md D2），但模板的方块是先算好的。官方村庄的处理器只看原来是不是水（雪原、针叶林的路还看是不是 `minecraft:ice`），地物片不放这两种（冰堆是蓝冰和浮冰），所以没有差别。
- **含水看邻区块时看的是没有结构的地形**：原版看生成的先后（design.md D4）。
- **`/place` 的三种都不灌水**：放在水里的栅栏、楼梯是干的，原版会灌上（`StructurePlaceSettings` 默认 `APPLY_WATERLOGGING`）。拼的时候不看世界里已有的方块。
- **灌上水以后不排流体的刻**：原版 `SimpleWaterloggedBlock.placeLiquid` 会排一次，旁边是空气时水会流出去；村庄的模板不挖水，没找到碰得到的地方。
- **`list` 片的各部分一次算好**：原版后一个部分的处理器看得到前一个写的方块，地物放不成时后面的也不放。官方的村庄没有 `list` 片。
- **引擎没有的实体照旧跳过**：村民、铁傀儡由村民那条线加。
