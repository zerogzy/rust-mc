# 已知缺口

- **超平坦世界没有村庄**：原版默认的超平坦（`world_preset/flat.json`）带 `minecraft:villages` 和 `minecraft:strongholds`。`crates/world/src/flat.rs` 还没有结构，要另开一个变更。
- **`/place structure` 和 `/place jigsaw` 不放地物片**：干草堆、树这些没有，计数（design.md D3）。
- **模板全在地物片前面写**：原版照片的先后交错（design.md D2）。
- **含水看邻区块时看的是没有结构的地形**：原版看生成的先后（design.md D4）。
- **引擎没有的实体照旧跳过**：村民、铁傀儡由村民那条线加。
