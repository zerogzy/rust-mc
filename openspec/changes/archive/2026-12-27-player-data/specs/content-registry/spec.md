## MODIFIED Requirements

### Requirement: 存档写全名

存档里的方块和物品 SHALL 写全名：方块写 `命名空间:路径[属性=值,…]`，物品写 `命名空间:路径`；存档版本 SHALL 是 3。版本高于 3 的存档 SHALL 拒绝读取，报错里含有存档的版本号。

#### Scenario: 方块名表写全名

- **WHEN** 在世界里放下 `minecraft:oak_log[axis=x]` 和 `immersiveengineering:workbench` 后保存
- **THEN** 区域文件的方块名表里有 `minecraft:oak_log[axis=x]`，还有以 `immersiveengineering:workbench` 开头的一项；没有不带 `:` 的名字

#### Scenario: 物品写全名

- **WHEN** 玩家物品栏第 0 格是 3 个 `kaleidoscope_cookery:tomato`，保存
- **THEN** 这个玩家的文件（`players/data/<uuid>.json`）里物品栏第 0 格的 id 是 `kaleidoscope_cookery:tomato`，数量 3

#### Scenario: 写进去读回来一样

- **WHEN** 世界里改过方块、箱子里放了物品、玩家物品栏里有东西，保存后重新读这个存档
- **THEN** 每一格方块状态、每个箱子每一格的物品和数量、玩家物品栏每一格都和保存前一样

#### Scenario: 拒绝更新的存档

- **WHEN** 读一个版本号是 4 的存档
- **THEN** 读取失败，报错信息里含有 4，存档文件没有被改动
