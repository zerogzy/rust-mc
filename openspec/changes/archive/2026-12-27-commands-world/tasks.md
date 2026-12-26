## 1. 边界

- [x] 1.1 `sim::border`：状态、渐变、存读；`Level::border`，`begin_tick` 走一步
- [x] 1.2 挡住移动（玩家、生物、蜜蜂、掉落物、下落方块、盔甲架、投射物），边界外受伤
- [x] 1.3 不能动、不生成、活塞、方块实体、出生点
- [x] 1.4 场景测试（子代理写）：`crates/game/tests/scenario/world_border.rs`；跑 `cargo test -p sim -p game`；提交

## 2. 命令

- [x] 2.1 `/worldborder`、`/forceload`，强制加载的区块走刻、存读
- [x] 2.2 `/clone`：分堆、方块实体、计划刻、`move`、`strict`
- [x] 2.3 `/spreadplayers`：`peek`、迭代、传送
- [x] 2.4 从 `UNDONE` 删掉四个名字；场景测试（子代理写）：`crates/game/tests/scenario/commands_world_rules.rs`；跑 `cargo test -p sim -p game`；提交

## 3. 画面

- [x] 3.1 四面墙、红边、存档接线；单元测试；跑 `cargo test -p client`；提交
- [x] 3.2 视图 `commands:world`、`commands:border` 走真实输入，跑一次看截图

## 4. 收尾

- [x] 4.1 自查一次写 `review.md`（场景对照、对源码、变异检查）；没做的写 `debt.md`；`bench_hooks` 跑一次写 `bench.md`
- [x] 4.2 合 main，CI 和本机两半在同一个提交上通过（`3cabf751`，CI 51970752205）
- [x] 4.3 拿 `merge.lock` 归档、合回、推送、删分支；收尾说明和留言板
