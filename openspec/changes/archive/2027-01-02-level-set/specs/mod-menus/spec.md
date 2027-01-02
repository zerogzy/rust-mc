# Spec Delta

## MODIFIED Requirements

### Requirement: 方块实体自己的数据随存档

方块实体类型 SHALL 能带一份自己的数据：方块实体建出来时用默认值，方块行为和每刻回调里能取出来改，存档时调它的 `save_additional`、读档时调 `load_additional`（照 `BlockEntity.saveAdditional`、`loadAdditional`）。同一个方块改属性时数据 SHALL 留着，换成别的方块时一起没了。当前存档格式里没有这份数据时 SHALL 照常读，数据是默认值。版本低于 4 的世界按 level-storage 拒绝打开。

#### Scenario: 存下再读回来

- **WHEN** 把 `rmc_test_a:bin` 数据里的 `label` 改成 `甲`，存档再读档
- **THEN** 读回来的 `label` 是 `甲`

#### Scenario: 旧存档没有数据

- **WHEN** 读一份方块实体记录里没有这份数据的存档，这一格是 `rmc_test_a:bin`，格子 0 有 5 个圆石
- **THEN** 读得出来，格子 0 是 5 个圆石，`label` 是空串

#### Scenario: 换方块就没了

- **WHEN** `label` 是 `甲` 的 `rmc_test_a:bin` 换成石头，再换回 `rmc_test_a:bin`
- **THEN** `label` 是空串
