## MODIFIED Requirements

### Requirement: 原版世界的世界出生点

用预设 `minecraft:normal` 新建世界时，世界出生点 SHALL 照原版 26.3 `MinecraftServer.setInitialSpawn`：按噪声设置的 `spawn_target` 找到出生区块，绕着它按原版的次序试 11×11 个区块，每个区块里先 x 后 z 取第一个站得住的位置；都不行就用出生区块中间、y = 64。海底和水里 MUST NOT 算站得住。`minecraft:flat` SHALL 同样找，出生区块是 (0, 0)（`ChunkGenerator.getOrigin` 的默认值）。别的预设 SHALL 沿用原来的规则。

#### Scenario: 出生区块和原版一样

- **WHEN** 对导出的每个种子求出生区块
- **THEN** 和原版 `ChunkGenerator.getOrigin` 给的完全相同

#### Scenario: 世界出生点和原版对得上

- **WHEN** 对导出的每个种子求世界出生点
- **THEN** 和原版在同样去掉洞穴的地形上算的相同；因为地物叠加的次序不同而不一样的种子逐个列在测试里，写明差多少；不放地物时全部相同

#### Scenario: 不在水里

- **WHEN** 取任意几个种子求世界出生点，出生区块周围有陆地
- **THEN** 出生点下面一格顶面是整格的，出生点那一格和上面一格没有液体

#### Scenario: 别的预设不变

- **WHEN** 用真实地球或厚平地新建世界
- **THEN** 没有世界出生点，玩家照原来的规则在原点附近落地

#### Scenario: 超平坦

- **WHEN** 用 `minecraft:flat` 新建世界
- **THEN** 世界出生点是 (0, −60, 0)，存进 `world.json`
