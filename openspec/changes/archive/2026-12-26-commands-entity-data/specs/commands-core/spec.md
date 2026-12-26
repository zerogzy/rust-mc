## MODIFIED Requirements

### Requirement: 引擎没有的内容

原版有、引擎没有的内容 SHALL 解析得过，并在解析结果里列为缺；原版也没有的 SHALL 照原版报错。执行到缺的内容时 SHALL 报错，说明缺什么；`give` 带的组件 SHALL 忽略，其余照样执行。

#### Scenario: 列为缺

- **WHEN** 解析 `summon zombie ~ ~ ~`、`give @s stone[custom_name="x"]`、`loot spawn ~ ~ ~ loot a:b`、`advancement grant @s everything`
- **THEN** 都解析得过，每条都列出缺的东西

#### Scenario: 执行时

- **WHEN** 执行 `give @s stone[custom_name="x"] 2` 和 `loot spawn ~ ~ ~ loot a:b`
- **THEN** 前一条给了 2 个石头；后一条失败，说明里有缺的东西

#### Scenario: 原版也没有

- **WHEN** 解析 `summon minecraft:nosuch`
- **THEN** 报 `argument.resource.not_found`

### Requirement: 实体标签

照 `TagCommand`。`tag <目标> add|remove|list` SHALL 改实体（玩家、生物、掉落物、命令实体）的标签；`summon` 的 NBT 里有 `Tags` 时 SHALL 带上；实体的 NBT 里的 `Tags` 就是这些标签。

#### Scenario: 加、减、列

- **WHEN** 对玩家执行 `tag @s add a`、再执行一次、`tag @s list`、`tag @s remove a`、再执行一次
- **THEN** 第一次返回 1，第二次报 `commands.tag.add.failed`，`list` 返回 1，第一次 `remove` 返回 1，第二次报 `commands.tag.remove.failed`

#### Scenario: 召唤时带标签

- **WHEN** 执行 `summon pig ~ ~ ~ {Tags:["m","n"]}`
- **THEN** 选 `@e[tag=m,tag=n]` 得到这头猪；`data get entity @e[tag=m,limit=1] Tags` 的反馈里是 `["m", "n"]`
