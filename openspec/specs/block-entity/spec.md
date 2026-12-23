# block-entity Specification

## Purpose

模组方块带方块实体：在方块所在的位置存一组格子，随存档保存，方块没了时里面的东西掉出来，能用通用的箱子界面打开。命名和语义照原版 26.3 的 `BlockEntityType`、`EntityBlock`、`BlockEntity`、`BaseContainerBlockEntity`、`ChestMenu`、`ContainerOpenersCounter`。方块实体的每刻回调、自定义菜单类型和界面不在本能力里。

## Requirements

### Requirement: 注册方块实体类型

模组 SHALL 能在初始化时注册方块实体类型：名字（用这个模组的命名空间）、带它的方块列表（照 `BlockEntityType` 的 `validBlocks`）、格子数（对应 `BaseContainerBlockEntity.getContainerSize`）、容器标题的翻译键（对应 `getDefaultName`）。格子数 SHALL 是 9 的倍数，最少 9、最多 54。一个方块最多属于一种方块实体类型。列表里的方块名 SHALL 是已经注册的方块。不满足时 SHALL 启动失败，报错信息里含有类型的名字。

#### Scenario: 注册成功

- **WHEN** 测试模组注册方块实体类型 `rmc_test_a:crate`，方块列表是 `rmc_test_a:crate`，27 格，标题键 `container.rmc_test_a.crate`
- **THEN** 启动成功，按方块 `rmc_test_a:crate` 查得到这个类型，格子数是 27

#### Scenario: 格子数不是 9 的倍数

- **WHEN** 测试模组注册方块实体类型 `rmc_test_a:bad`，格子数写 10
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:bad`

#### Scenario: 一个方块属于两种类型

- **WHEN** 测试模组注册的 `rmc_test_a:crate` 和 `rmc_test_a:crate2` 两种类型的方块列表里都有方块 `rmc_test_a:crate`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:crate2`

#### Scenario: 列表里有没注册的方块

- **WHEN** 测试模组注册方块实体类型 `rmc_test_a:ghost`，方块列表里写了没注册过的 `rmc_test_a:nothing`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:ghost`

### Requirement: 方块实体跟着方块建和移除

带方块实体的方块被写进世界某个位置时（玩家放置、命令、方块行为，任何途径），这个位置 SHALL 建一个方块实体，格子数照类型、全空（照 `EntityBlock.newBlockEntity`、`LevelChunk.setBlockState`）。这个位置换成不属于同一类型的方块时，方块实体 SHALL 被移除。只是同一个方块改了属性（比如朝向）时，方块实体和格子里的东西 SHALL 留着。不属于任何类型的模组方块 SHALL NOT 有方块实体。

#### Scenario: 放下就有

- **WHEN** 在 (0, 64, 0) 写入 `rmc_test_a:crate`
- **THEN** 这一格有方块实体，有 27 个格子，全是空的

#### Scenario: 换成别的方块就没了

- **WHEN** (0, 64, 0) 是 `rmc_test_a:crate`，把这一格写成 `minecraft:stone`
- **THEN** 这一格没有方块实体

#### Scenario: 改属性时留着

- **WHEN** (0, 64, 0) 的 `rmc_test_a:crate` 格子 0 里有 5 个圆石，把这个方块的 `facing` 从 `north` 改成 `east`
- **THEN** 这一格的方块实体还在，格子 0 还是 5 个圆石

#### Scenario: 不属于任何类型的方块没有

- **WHEN** 在 (0, 64, 0) 写入不属于任何方块实体类型的 `rmc_test_a:plain`
- **THEN** 这一格没有方块实体

### Requirement: 格子里的东西随存档

方块实体格子里的东西 SHALL 随世界一起存、一起读（对应 `BlockEntity.saveAdditional`、`loadAdditional` 和 `ContainerHelper.saveAllItems`、`loadAllItems`）：存下再读回来，每一格的物品、数量、耐久都和存之前一样。存档格式 SHALL NOT 变：存档版本号和本变更之前相同，本变更之前写的存档 SHALL 照常读得出来。

#### Scenario: 存下再读回来一样

- **WHEN** `rmc_test_a:crate` 的格子 0 放 5 个圆石、格子 13 放 1 把耐久用掉 10 的铁镐、格子 26 放 16 个 `rmc_test_a:snack`，存档，再读回来
- **THEN** 这一格的方块实体格子 0 是 5 个圆石，格子 13 是 1 把耐久用掉 10 的铁镐，格子 26 是 16 个 `rmc_test_a:snack`，其余 24 格是空的

#### Scenario: 存档版本号不变

- **WHEN** 存一个有 `rmc_test_a:crate` 方块实体的世界
- **THEN** 存档里写的版本号和 main（提交 `de98bc8`）写出来的相同

#### Scenario: 旧存档读得出来

- **WHEN** 读一份用 main（提交 `de98bc8`）的代码写出来的存档，里面有一个放了 5 个圆石的原版箱子
- **THEN** 读档成功，箱子格子里是 5 个圆石

### Requirement: 方块没了时格子里的东西掉出来

带格子的方块实体所在的方块被换成不属于同一类型的方块时（玩家挖掉、命令换掉，任何途径），格子里每一叠物品 SHALL 各掉成一个掉落物，位置在这一格的范围里（照 `BlockEntity.preRemoveSideEffects`、`Containers.dropContents`）。掉落物的物品、数量、耐久和格子里的一样，不多不少。创造模式挖掉时格子里的东西也 SHALL 掉出来。

#### Scenario: 生存模式挖掉

- **WHEN** (0, 64, 0) 的 `rmc_test_a:crate` 格子 0 有 5 个圆石、格子 13 有 1 把耐久用掉 10 的铁镐，生存玩家把它挖掉
- **THEN** 世界里多了一个 5 个圆石的掉落物和一个 1 把铁镐（耐久用掉 10）的掉落物，两个的坐标都在 x 0 到 1、y 64 到 65、z 0 到 1 之间；这一格没有方块实体

#### Scenario: 创造模式挖掉

- **WHEN** (0, 64, 0) 的 `rmc_test_a:crate` 格子 0 有 5 个圆石，创造模式的玩家把它挖掉
- **THEN** 世界里多了一个 5 个圆石的掉落物

#### Scenario: 被命令换掉

- **WHEN** (0, 64, 0) 的 `rmc_test_a:crate` 格子 0 有 5 个圆石，事件处理器交出命令把这一格换成空气
- **THEN** 世界里多了一个 5 个圆石的掉落物

#### Scenario: 空的不多掉东西

- **WHEN** 27 格全空的 `rmc_test_a:crate` 被创造模式的玩家挖掉
- **THEN** 世界里没有多出掉落物

### Requirement: 打开通用容器界面

模组方块的行为在右键处理里 SHALL 能让玩家打开这一格的容器。打开的是现有的箱子界面：9 列，排数 = 格子数 ÷ 9（照 `ChestMenu`，27 格对应 `ChestMenu.threeRows`），上面是容器的格子，下面是玩家的背包。界面标题 SHALL 用类型注册时给的翻译键。在界面里放进、拿出的物品就是方块实体格子里的物品。行为没有要求打开时 SHALL NOT 打开界面。

#### Scenario: 右键打开三排

- **WHEN** 玩家右键 `rmc_test_a:crate`（27 格，标题键 `container.rmc_test_a.crate`），它的行为要求打开容器
- **THEN** 玩家打开了对着这一格的容器界面，3 排 9 列，标题键是 `container.rmc_test_a.crate`

#### Scenario: 排数跟着格子数

- **WHEN** 玩家分别右键 9 格的 `rmc_test_a:crate_small` 和 54 格的 `rmc_test_a:crate_big`
- **THEN** 前一个界面是 1 排，后一个是 6 排

#### Scenario: 放进去的东西在方块实体里

- **WHEN** 玩家打开 `rmc_test_a:crate` 的界面，把背包里的 5 个圆石放进第 1 排第 1 格，关上界面
- **THEN** 这一格方块实体的格子 0 是 5 个圆石，玩家背包里少了 5 个圆石

#### Scenario: 行为没要求就不打开

- **WHEN** 玩家右键 `rmc_test_a:crate_locked`（带方块实体，行为在右键处理里返回没处理）
- **THEN** 没有打开界面

### Requirement: 第一个人打开和最后一个人关上时的回调

注册方块实体类型时 SHALL 能给“打开”和“关上”两个回调：没有人开着这一格的容器时有人打开，调一次“打开”；最后一个开着它的人关上，调一次“关上”（照 `ContainerOpenersCounter.onOpen`、`onClose`）。回调里拿得到位置和方块状态，可以在这个位置放声音。已经有人开着时再有人打开、还有人开着时有人关上，SHALL NOT 调用。

#### Scenario: 一个人开关各一次

- **WHEN** 一个玩家打开 `rmc_test_a:crate` 的界面再关上
- **THEN** “打开”回调被调用 1 次，“关上”回调被调用 1 次，先“打开”后“关上”

#### Scenario: 回调里放的声音

- **WHEN** `rmc_test_a:crate` 的“打开”回调在方块位置放声音 `rmc_test_a:block.crate_open`、音量 0.5，一个玩家打开它
- **THEN** 世界在这一格的位置放了一次 `rmc_test_a:block.crate_open`，音量 0.5

#### Scenario: 两个人开着时只调一次

- **WHEN** `rmc_test_a:crate` 先后被打开两次（两个人都开着），然后关上一次，再关上一次
- **THEN** “打开”回调一共被调用 1 次；第一次关上后“关上”回调是 0 次，第二次关上后是 1 次
