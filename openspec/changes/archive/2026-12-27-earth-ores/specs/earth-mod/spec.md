## ADDED Requirements

### Requirement: 矿跟着模组走

按离地面多深放矿的那张表和放法 SHALL 在 `real_earth` 里，底层没有。真实地球里每一格矿 SHALL 和搬之前一样；模组 SHALL 照旧能按原版的放置名（`neoforge:remove_features`）去掉它们。

#### Scenario: 搬之前之后一样

- **WHEN** 没有地物表，用固定的种子和地面高度放 64 列的矿
- **THEN** 结果的哈希等于搬之前的代码算出的值

#### Scenario: 去掉煤矿

- **WHEN** 修改器从 `#minecraft:is_overworld` 删 `minecraft:ore_coal_lower` 和 `minecraft:ore_coal_upper`，在真实地球的平地替身上生成
- **THEN** 没有 `coal_ore`，别的矿还在
