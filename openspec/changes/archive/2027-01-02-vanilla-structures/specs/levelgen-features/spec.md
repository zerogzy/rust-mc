## MODIFIED Requirements

### Requirement: 整套装饰和原版一致
crate SHALL 能给一个铺好地表的区块做整套装饰：按群系的地物清单、阶段和总次序依次放地物。只放主世界群系在地表以上的地物，地下的只放深暗之域的 `sculk_patch_deep_dark`，其余跳过。改动的方块 MUST 和原版在同样条件下的结果逐方块相同。

#### Scenario: 各种群系的区块
- **WHEN** 对对照数据里的每个区块（3 个种子，覆盖主世界的地表群系）生成地形并装饰
- **THEN** 改动过的方块的位置和状态和原版导出的完全相同，一个不多一个不少

#### Scenario: 相邻区块依次装饰
- **WHEN** 在同一份地形上按给定次序依次装饰 3×3 个区块
- **THEN** 最后的方块和原版导出的完全相同

#### Scenario: 幽匿斑块
- **WHEN** 在对照数据的各种地形上分别放 `sculk_patch_deep_dark` 和 `sculk_patch_ancient_city`
- **THEN** 每次是否放成、改动位置和方块的全部属性都与原版 26.3 导出相同
