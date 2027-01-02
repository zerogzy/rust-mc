# level-storage Specification

## Purpose

规定几个世界的存档放在哪些目录、哪些内容是整个服务器一份、旧格式的世界怎么拒绝。目录照原版 26.3 的 `LevelStorageSource.getDimensionPath`。

## Requirements

### Requirement: 每个维度一个目录

每个世界自己的东西 SHALL 写在世界目录的 `dimensions/<命名空间>/<路径>/`，主世界是 `dimensions/minecraft/overworld/`（照 `DimensionType.getStorageFolder`）：方块改动在 `region/`，生物、掉落物、方块实体、计划刻、世界边界、强制加载的区块、挂在世界上的模组数据在 `level.json`，生成过的区块在 `generated.json`，命令改过的群系在 `biomes.json`。`world.json` SHALL 只有整个服务器一份的：名字、种子、全部维度、时间、天气、规则、出生点、命令数据、挂在服务器上的模组数据。

#### Scenario: 存在哪

- **WHEN** 有主世界和 `rmc_test:cave`，各改一个方块，存档
- **THEN** `dimensions/minecraft/overworld/region/r.0.0.bin`、`dimensions/rmc_test/cave/region/r.0.0.bin` 和两个 `level.json` 都在；世界目录下没有 `regions`；`world.json` 里没有 `mobs`、`drops`、`level`

#### Scenario: 存了再开

- **WHEN** 两个世界里各有改过的方块、装了 5 个圆石的箱子、一只猪、一叠掉落物、一个还差 7 刻的计划刻，主世界的边界直径是 100，`rmc_test:cave` 强制加载了 (2, 3)；存档，关掉，再打开
- **THEN** 每个世界里各是自己原来的那些，数目和位置都一样；边界和强制加载各在原来的世界

#### Scenario: 命令数据认得别的世界的生物

- **WHEN** 给 `rmc_test:cave` 里的猪加标签 `甲`，给主世界的牛加标签 `乙`，存档再打开
- **THEN** 猪有标签 `甲`，牛有标签 `乙`

#### Scenario: 一个维度的文件写不了

- **WHEN** `dimensions/rmc_test/cave/region/r.0.0.bin` 被占着写不了，存档
- **THEN** 报存档没写成，别的文件都写好了；放开以后下一次存档把它写好

#### Scenario: 一个维度的 `level.json` 坏了

- **WHEN** `dimensions/rmc_test/cave/level.json` 和它的备份都是乱码
- **THEN** 世界打不开，原因里有这个文件的路径，坏文件留着

### Requirement: 写到一半断电

存档写到一半断电以后 SHALL 打得开，`level.json` 和 `world.json` SHALL 用同一次存的（备份还在时），命令挂在实体上的数据 SHALL NOT 挂到别的实体上。

#### Scenario: 只写了维度的文件

- **WHEN** 第一次存档时牛排第一、有标签 `甲`；第二次存档前在牛前面加了一只猪，只有 `level.json` 写成了，`world.json` 还是第一次的
- **THEN** 打得开，有标签 `甲` 的只有牛，没有第二次才有的猪

#### Scenario: 备份也对不上

- **WHEN** 同上，`level.json` 的备份也不是第一次的
- **THEN** 打得开，生物是 `level.json` 里的，猪和牛都没有标签 `甲`，日志里有一条警告

### Requirement: 旧格式的世界不打开

存档版本低于 4 的世界 SHALL NOT 打开：世界列表标成读不了，原因写明是旧格式的存档、它的版本号，要新建世界；专用服务器不启动，日志里是同样的原因。它的文件 SHALL 一个都不改、不加、不删。

#### Scenario: 单人

- **WHEN** 存档目录里有一个版本 3 的世界，有 `world.json`、`regions/r.0.0.bin`
- **THEN** 世界列表里这一项的 `broken` 含「旧格式」和「3」；打开它报同样的原因；目录里的文件名和内容和原来一样，没有多出 `lock`、`dimensions`

#### Scenario: 没写版本号

- **WHEN** `world.json` 里没有 `version`
- **THEN** 和版本 3 的一样拒绝

#### Scenario: 专用服务器

- **WHEN** `level-name` 指着版本 3 的世界
- **THEN** 服务器起不来，原因含「旧格式」，文件没有动

#### Scenario: 不拿备份充数

- **WHEN** `world.json` 是版本 3，`world.json.bak` 是乱码
- **THEN** 原因是旧格式，两个文件都没有改名
