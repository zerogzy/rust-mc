# Tasks

照冲刺的做法：不派审查子代理，自己审一遍写进 `review.md`；变异检查一处；CI 先推 `change/vanilla-biome-spawns-ci`。每组先写场景测试再写实现，单项测试过了一起提交。

## 1. 名单和标签

- [x] 1.1 导出 NeoForge 的 `c:` 群系标签（`tools/生物导出/群系标签.py` → `crates/world/data/neoforge_biome_tags.json`）。验证：条数和参考里的文件数一样。
- [x] 1.2 `world::biome` 读名单、概率、`spawn_costs`；`View` 加 `biome_at`、`biome_data` 并转发。验证：`cargo check --workspace --all-targets`。
- [x] 1.3 `sim::mob::biome_spawns` 建名单、跑群系修改器。验证：场景「和官方 jar 一样」「没有怪物的群系」（本机，写在 `scenario/vanilla_biomes.rs`，它已经在 `tools/ci/test.ps1` 的清单里），「企鹅只在下雪的群系」「删掉一种」（CI）。

## 2. 生成

- [x] 2.1 区块生成时放的动物、每刻的自然生成（D4、D5）。验证：场景「抽中引擎没有的生物」「两个群系各生各的」「走开再回来」「动物的上限」「离玩家太近」（CI，`scenario/biome_spawns.rs`）。
- [x] 2.2 结构的 `spawn_overrides`（D7）。验证：场景「结构换掉名单」四条，前三条在 CI，「数据包里的结构」在本机（`scenario/vanilla_structures.rs`）。
- [x] 2.3 动了热路径：`bench_hooks` 加有群系的一项，改前改后各量一次，数字写进 `bench.md`。

## 3. 收尾

- [x] 3.1 自己审一遍写 `review.md`；变异检查：抽种类时固定用原点的群系，「两个群系各生各的」要失败（推 `-mut-ci`）。
- [x] 3.2 `debt.md`：缺的 46 种、官方结构没启用、变种。
- [x] 3.3 合最新的车头，CI 两半都过；归档；留言板报头。
