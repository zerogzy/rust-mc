# Spec Delta

## REMOVED Requirements

### Requirement: 格子里的东西随存档

**Reason**: 它保证存档版本号不变、旧存档读得出来；存档换成 26.3 的目录以后两条都不成立（`level-storage`「旧格式的世界不打开」）。
**Migration**: 存下再读回来一样的那一条在新增的「格子里的东西跟着世界存」里，旧世界要新建。

## ADDED Requirements

### Requirement: 格子里的东西跟着世界存

方块实体格子里的东西 SHALL 随世界一起存、一起读（对应 `BlockEntity.saveAdditional`、`loadAdditional` 和 `ContainerHelper.saveAllItems`、`loadAllItems`）：存下再读回来，每一格的物品、数量、耐久都和存之前一样。

#### Scenario: 存下再读回来一样

- **WHEN** `rmc_test_a:crate` 的格子 0 放 5 个圆石、格子 13 放 1 把耐久用掉 10 的铁镐、格子 26 放 16 个 `rmc_test_a:snack`，存档，再读回来
- **THEN** 这一格的方块实体格子 0 是 5 个圆石，格子 13 是 1 把耐久用掉 10 的铁镐，格子 26 是 16 个 `rmc_test_a:snack`，其余 24 格是空的
