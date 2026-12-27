## MODIFIED Requirements

### Requirement: 旧存档能读

版本 2 的存档（改动之前的程序写的）SHALL 能读：名字按「名字的写法」和「别名」找到新的 id。读回来的方块、物品、机器状态 SHALL 和改动之前读到的一样。再保存时 SHALL 写成版本 3 的全名。

#### Scenario: 读版本 2 的样本存档

- **WHEN** 读测试数据里的版本 2 样本存档（见 design.md）
- **THEN** 样本记下的每一格方块状态、每个方块实体里的物品、玩家物品栏每一格，和改动之前的程序读到的一样

#### Scenario: 旧存档再保存

- **WHEN** 读版本 2 的样本存档后保存，再读一次
- **THEN** 存档版本是 3，方块名表里没有不带 `:` 的名字；读回来的方块和物品和第一次读到的一样

#### Scenario: 旧设置里的物品名

- **WHEN** 读 JEI 的设置文件 `jei.json`，书签里有物品 `cookery_tomato`
- **THEN** 书签里是 `kaleidoscope_cookery:tomato`；再写出这份设置，书签写的是 `kaleidoscope_cookery:tomato`

