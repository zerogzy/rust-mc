# Spec Delta

## MODIFIED Requirements

### Requirement: 已生成的区块不动

新加的地物 SHALL 只进还没生成过的区块。存档 SHALL 记下每个区块生成时有哪些地物；以后装的地物不进这些区块，以后删掉的自带矿在这些区块里照旧。当前存档格式缺少这份记录时，玩家改过的普通区块 SHALL 当作已经生成过。划出来的区块不算生成过。版本低于 4 的世界按 level-storage 拒绝打开。

#### Scenario: 后装的地物不进去过的区块

- **WHEN** 没有地物时新建世界、加载 (0, 0) 周围的区块、保存关闭；装上 `rmc_test_g:marker` 再打开，加载 (0, 0) 和从没去过的 (100, 100)
- **THEN** 区块 (0, 0) 和第一次逐格一样，区块 (100, 100) 里有 `marker`

#### Scenario: 再存再开还是一样

- **WHEN** 接着上一个场景保存关闭，再打开
- **THEN** (0, 0) 还是没有 `marker`，(100, 100) 和上次逐格一样

#### Scenario: 旧存档

- **WHEN** 当前格式的存档没有 `generated.json`，玩家改过区块 (3, 3) 的一格；装上 `marker` 打开
- **THEN** 区块 (3, 3) 没有 `marker`，玩家改过的那一格还在，没改过的区块 (5, 5) 里有 `marker`

#### Scenario: 记录坏了

- **WHEN** `generated.json` 和它的备份都是乱码
- **THEN** 世界照常打开，有一条警告含 `generated.json`，按缺少生成记录处理
