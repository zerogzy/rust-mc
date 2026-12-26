## MODIFIED Requirements

### Requirement: 真实地球是模组

模组 `real_earth` SHALL 登记生成器和预设 `real_earth:earth`，老名字 `rmc:earth` SHALL 是它们的别名。它 SHALL 在游戏的模组列表里，默认不装，`--mods` 里写上才装。生成的每一格 SHALL 和搬家之前一样。

#### Scenario: 登记的预设

- **WHEN** 只装 `real_earth`，列出世界预设
- **THEN** 依次是 `minecraft:normal`、`minecraft:flat`、`real_earth:earth`；按 `rmc:earth` 查得到 `real_earth:earth`

#### Scenario: 逐方块不变

- **WHEN** 用平地代替地球数据，分别生成（地面 y = 200、石头、`Cfb`，地底全放出来）和（地面 y = 90、草方块、`ET`，地底不放）的区块 (0, 0) 和 (−3, 7)
- **THEN** 逐方块的哈希是 `0x76363eee869d21ea` 和 `0xda892e9709c1700f`

#### Scenario: 默认不装

- **WHEN** 不带 `--mods` 启动，列出世界预设
- **THEN** 只有 `minecraft:normal` 和 `minecraft:flat`
