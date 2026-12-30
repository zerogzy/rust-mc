# 留着没做的

- 把村民赶下床（`kickVillagerOutOfBed`）：由村民那条线接在 `Game::lie_down` 里。
- 有人睡着时自动存了盘、接着程序崩溃：床留着 `occupied=true`，要拆掉重放。26.3 存了 `sleeping_pos`，读玩家时叫醒（`ServerPlayer.readAdditionalSaveData`），我们的玩家存档没有这一项。
- 炼药锅的玻璃瓶由药水那条线做；水下的岩浆桶和细雪桶、洗潜影盒的声音、着火的生物进炼药锅，没有排。
- 堆肥桶的粒子位置（`handleFill` 按堆的高度散开）和床头在世界边界外，没有排。
