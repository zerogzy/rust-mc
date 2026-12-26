## MODIFIED Requirements

### Requirement: 引擎没有的内容

原版有、引擎没有的内容 SHALL 解析得过，并在解析结果里列为缺；原版也没有的 SHALL 照原版报错。执行到缺的内容时 SHALL 报错，说明缺什么。物品的组件 SHALL 原样带上，引擎用不上的也不算缺。

#### Scenario: 列为缺

- **WHEN** 解析 `summon zombie ~ ~ ~`、`give @s enchanted_book`、`setblock ~ ~ ~ grindstone`
- **THEN** 都解析得过，每条都列出缺的东西

#### Scenario: 执行时

- **WHEN** 执行 `give @s stone[custom_name="x"] 2` 和 `summon zombie ~ ~ ~`
- **THEN** 前一条给了 2 个叫 `x` 的石头；后一条失败，说明里有缺的东西

#### Scenario: 原版也没有

- **WHEN** 解析 `summon minecraft:nosuch`
- **THEN** 报 `argument.resource.not_found`
