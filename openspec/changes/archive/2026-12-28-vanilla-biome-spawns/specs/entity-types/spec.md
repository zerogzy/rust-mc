## MODIFIED Requirements

### Requirement: 自然生成的登记

模组 SHALL 能登记群系修改器的类型（照 NeoForge `BIOME_MODIFIER_SERIALIZERS`）和生成位置规则（照 `RegisterSpawnPlacementsEvent.register`）。启动时引擎读各模组 jar 的 `data/<命名空间>/neoforge/biome_modifier/*.json`，按 `type` 交给登记的类型，由它回答哪些气候带加哪些生成项（类型、权重、一群几只）。有群系的世界（原版世界）里按真正的群系回答，见 `biome-spawns`；没有群系的世界用五个气候带代替，下面和本条的场景说的都是气候带：寒冷带带群系标签 `c:is_snowy`、`c:is_cold`，五个带都带 `c:is_overworld`，别的标签哪个带都没有；群系标签文件从 jar 的 `data/<命名空间>/tags/worldgen/biome/` 读。加的生成项排在这个气候带原有名单的后面，生成时还要过登记的位置规则。`type` 没人登记的文件 SHALL 写一条警告后跳过。

#### Scenario: 修改器加的生成项进了名单

- **WHEN** 测试模组登记修改器类型 `rmc_test_e:add`（给包含标签里的气候带加一项）；测试 jar 里的修改器文件写着类型 `rmc_test_e:critter`、权重 7、一群 2～3 只、包含 `#c:is_snowy`
- **THEN** 寒冷带的名单是原有 2 项后面多一项 `critter` 权重 7，它一群 2～3 只；另外四个气候带的名单不变

#### Scenario: 经过标签文件再指到群系标签

- **WHEN** 修改器文件的包含写 `#rmc_test_e:cold_places`，测试 jar 的 `data/rmc_test_e/tags/worldgen/biome/cold_places.json` 里是 `#c:is_snowy`
- **THEN** 寒冷带的名单多了这一项

#### Scenario: 位置规则不过就不生成

- **WHEN** `critter` 的位置规则是"脚下是草方块"；寒冷带的一块地表全是雪块，在这里放一群 `critter`
- **THEN** 一只也没有生成

#### Scenario: 位置规则过了就生成

- **WHEN** 同上，但地表是草方块，在这里放一群 `critter`
- **THEN** 生成了 2～3 只 `critter`，生物生成事件的原因是自然生成

#### Scenario: 没人登记的修改器类型

- **WHEN** 测试 jar 里有一个修改器文件，`type` 是 `nobody:thing`
- **THEN** 启动成功，日志里有一条警告，里面有 `nobody:thing` 和这个文件的路径；各气候带的名单不变
