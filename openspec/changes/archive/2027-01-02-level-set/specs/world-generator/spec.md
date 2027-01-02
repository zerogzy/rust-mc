# Spec Delta

## MODIFIED Requirements

### Requirement: 存档记生成器

存档 SHALL 记预设 id、维度类型的 id 和高度、生成器类型和它的设置，用可以缺省的字段。没有这些字段的存档 SHALL 当作真实地球或超平坦打开。生成器没有登记时 SHALL 不打开，报错里写明它的 id，存档文件不变。

#### Scenario: 存了再开

- **WHEN** 建 `minecraft:normal`、种子 12345 的世界，存档，再打开
- **THEN** 预设、最低高度、种子不变，区块 (0, 0) 逐方块一样

#### Scenario: 旧存档

- **WHEN** 打开 `world.json` 里没有这些字段的两个世界（存档版本是现在的）：一个有选地数据，一个没有
- **THEN** 前一个是真实地球，后一个是超平坦，高度都是 0 到 2048；改过的方块都在

#### Scenario: 缺生成器

- **WHEN** 打开一个生成器写着 `gone_mod:gen` 的存档
- **THEN** 打不开，报错里有 `gone_mod:gen`；`world.json` 的内容不变

#### Scenario: 新的超平坦

- **WHEN** 建 `minecraft:flat` 的世界，存档，再打开
- **THEN** 存档里有预设 `minecraft:flat` 和三种层；再打开高度是 −64 到 319，y = −64 是基岩，−61 是草方块

