## MODIFIED Requirements


### Requirement: 开关

模组 `vanilla_extra` SHALL 默认不装，模组目录里有 `vanilla_extra.dll` 或者写进 `--mods` 才装。它注册的内容 SHALL 用 `minecraft` 命名空间。不装时群系名单里的这些生物照旧抽中了也不放。

#### Scenario: 默认不装

- **WHEN** 模组目录是空的，不写 `--mods`
- **THEN** 装上的模组里没有 `vanilla_extra`，查不到 `minecraft:zombie`

#### Scenario: 放模组文件

- **WHEN** 模组目录里有 `vanilla_extra.dll`
- **THEN** 查得到 `minecraft:zombie`、`minecraft:skeleton`、`minecraft:creeper`、`minecraft:spider`，和物品 `minecraft:bow`、`minecraft:arrow`、四种刷怪蛋

#### Scenario: 名单认得它们

- **WHEN** 装上它，用官方 jar 建各群系的名单
- **THEN** 引擎不认识的生物是 26 种（不装时 46 种，每补一种少一种），平原的怪物名单里僵尸、骷髅、苦力怕、蜘蛛都有种类
