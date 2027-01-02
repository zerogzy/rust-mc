# Spec Delta

## REMOVED Requirements

### Requirement: 旧存档能读

**Reason**: 存档换成 26.3 的目录，版本低于 4 的世界不再打开（`level-storage`「旧格式的世界不打开」）。用户 2026-12-25 定：开发阶段旧存档可以不能用。
**Migration**: 没有转换，要新建世界。旧的设置文件 `jei.json` 照旧读得出来，见新增的「旧设置里的名字」。

## ADDED Requirements

### Requirement: 旧设置里的名字

设置文件里的旧物品名 SHALL 按「名字的写法」和「别名」找到新的 id，再写出时写全名。

#### Scenario: 旧设置里的物品名

- **WHEN** 读 JEI 的设置文件 `jei.json`，书签里有物品 `ie_lantern`
- **THEN** 书签里是 `immersiveengineering:lantern`；再写出这份设置，书签写的是 `immersiveengineering:lantern`

## MODIFIED Requirements

### Requirement: 存档写全名

存档里的方块和物品 SHALL 写全名：方块写 `命名空间:路径[属性=值,…]`，物品写 `命名空间:路径`；存档版本 SHALL 是 4。版本高于 4 的存档 SHALL 拒绝读取，报错里含有存档的版本号。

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

- **WHEN** 读一个版本号是 5 的存档
- **THEN** 读取失败，报错信息里含有 5，存档文件没有被改动

