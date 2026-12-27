## ADDED Requirements

### Requirement: 换成另一种物品的配方

数据包和模组 SHALL 能写 `minecraft:crafting_transmute` 配方：一件 `input` 加一件 `material`，合成出 `result`，`input` 附带的数据 SHALL 跟着走。`material_count` 不是 1 或产出不是 1 个的写法还不支持，SHALL 跳过这条并写一条含有配方 id 的警告。

#### Scenario: 附带的数据跟着走

- **WHEN** 模组配方把附带数据是 7 的铁斧加一把斧子换成钻石斧
- **THEN** 合成出一把附带数据是 7 的钻石斧

#### Scenario: 要两件材料

- **WHEN** 配方写了 `material_count` 是 2
- **THEN** 这条不加载，日志里有一条含有配方 id 的警告
