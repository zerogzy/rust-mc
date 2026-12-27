## MODIFIED Requirements

### Requirement: 自然生成

`waddles` SHALL 登记群系修改器类型 `waddles:penguin_spawn`（照 `PenguinSpawn.PenguinBiomeModifier`：群系在 `includeBiomes` 里、不在 `excludeBiomes` 里就加 `spawn` 写的生成项）和企鹅的生成位置规则（照 `AdeliePenguinEntity.canPenguinSpawn`：脚下的方块在标签 `waddles:penguin_spawnable_blocks` 里，并且这一格的亮度大于 8）。生成项和标签都从 jar 读：`add_penguin_spawn.json` 写的是企鹅、权重 10、一群 1～4 只，包含 `#waddles:spawn_include`（里面是 `#c:is_snowy`），排除 `#waddles:spawn_exclude`（`#c:is_forest`、`#c:is_mountain`、`#c:is_nether`）；能落脚的方块只有草方块。

#### Scenario: 寒冷带的名单多了企鹅

- **WHEN** `run/mods/` 里有 Waddles 的 jar，用游戏的模组列表启动
- **THEN** 寒冷气候带的自然生成名单是原有 2 项后面多一项企鹅、权重 10，企鹅一群 1～4 只；另外四个气候带的名单里没有企鹅

#### Scenario: 草方块上亮的地方能生成

- **WHEN** 寒冷带的一块平地地表是草方块，天空光 15；在这里放一群企鹅
- **THEN** 生成了 1～4 只企鹅

#### Scenario: 雪块上不生成

- **WHEN** 同上，但地表是雪块
- **THEN** 一只企鹅也没有生成

#### Scenario: 暗的地方不生成

- **WHEN** 地表是草方块，但落脚那一格的天空光和方块光都是 8
- **THEN** 一只企鹅也没有生成

#### Scenario: jar 不在就不自然生成

- **WHEN** 模组目录里没有 Waddles 的 jar，启动
- **THEN** 五个气候带的名单里都没有企鹅
