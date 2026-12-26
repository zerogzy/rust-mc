## MODIFIED Requirements

### Requirement: 缺口清单

函数库 SHALL 能给出每个函数用到了哪些引擎没有的东西；载入时每个有缺的函数写一条警告。

#### Scenario: 列出缺的

- **WHEN** 函数 `t:f` 有 `summon zombie ~ ~ ~` 和 `loot spawn ~ ~ ~ loot a:b`，`t:g` 没有缺的
- **THEN** 清单里 `t:f` 有两样，没有 `t:g`

#### Scenario: Factory Mechanics

- **WHEN** 载入 Factory Mechanics 1.0.1 的 jar
- **THEN** 196 个函数文件全部解析得过；清单列出有缺的函数各缺什么
