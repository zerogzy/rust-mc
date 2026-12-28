## MODIFIED Requirements

### Requirement: 老模块的内容挂回原模组

还没迁成模组的老模块，它们的方块和物品的 id SHALL 是原模组的 modid 加原路径（对照依据是 `tools/` 里各模组导出的 `*_facts.json.gz`）。改动之前用的名字 SHALL 登记成别名，按旧名字查到的 SHALL 是同一个东西。

#### Scenario: 被加过前缀的旧名字

- **WHEN** 分别查物品 `ie_lantern` 和方块 `ie_workbench`
- **THEN** 查到的 id 分别是 `immersiveengineering:lantern` 和 `immersiveengineering:workbench`

#### Scenario: 没加前缀的旧名字

- **WHEN** 查物品 `osmium_ore`
- **THEN** 查到的 id 是 `mekanism:osmium_ore`

#### Scenario: 旧名字一个不少

- **WHEN** 拿改动之前导出的全部方块状态名和物品名（测试数据，见 design.md）逐个查
- **THEN** 每个都查得到；方块状态的属性和值、物品的最大堆叠数和改动之前导出的一样

### Requirement: 存档写全名

存档里的方块和物品 SHALL 写全名：方块写 `命名空间:路径[属性=值,…]`，物品写 `命名空间:路径`；存档版本 SHALL 是 3。版本高于 3 的存档 SHALL 拒绝读取，报错里含有存档的版本号。

#### Scenario: 方块名表写全名

- **WHEN** 在世界里放下 `minecraft:oak_log[axis=x]` 和 `immersiveengineering:workbench` 后保存
- **THEN** 区域文件的方块名表里有 `minecraft:oak_log[axis=x]`，还有以 `immersiveengineering:workbench` 开头的一项；没有不带 `:` 的名字

#### Scenario: 物品写全名

- **WHEN** 玩家物品栏第 0 格是 3 个 `immersiveengineering:lantern`，保存
- **THEN** 这个玩家的文件（`players/data/<uuid>.json`）里物品栏第 0 格的 id 是 `immersiveengineering:lantern`，数量 3

#### Scenario: 写进去读回来一样

- **WHEN** 世界里改过方块、箱子里放了物品、玩家物品栏里有东西，保存后重新读这个存档
- **THEN** 每一格方块状态、每个箱子每一格的物品和数量、玩家物品栏每一格都和保存前一样

#### Scenario: 拒绝更新的存档

- **WHEN** 读一个版本号是 4 的存档
- **THEN** 读取失败，报错信息里含有 4，存档文件没有被改动

### Requirement: 旧存档能读

版本 2 的存档（改动之前的程序写的）SHALL 能读：名字按「名字的写法」和「别名」找到新的 id。读回来的方块、物品、机器状态 SHALL 和改动之前读到的一样。再保存时 SHALL 写成版本 3 的全名。

#### Scenario: 读版本 2 的样本存档

- **WHEN** 读测试数据里的版本 2 样本存档（见 design.md）
- **THEN** 样本记下的每一格方块状态、每个方块实体里的物品、玩家物品栏每一格，和改动之前的程序读到的一样；其中属于没装的模组的物品（样本里是农夫乐事和森罗厨房的番茄）照「认不得的名字」读成空的

#### Scenario: 旧存档再保存

- **WHEN** 读版本 2 的样本存档后保存，再读一次
- **THEN** 存档版本是 3，方块名表里没有不带 `:` 的名字；读回来的方块和物品和第一次读到的一样

#### Scenario: 旧设置里的物品名

- **WHEN** 读 JEI 的设置文件 `jei.json`，书签里有物品 `ie_lantern`
- **THEN** 书签里是 `immersiveengineering:lantern`；再写出这份设置，书签写的是 `immersiveengineering:lantern`
