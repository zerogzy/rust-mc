# vanilla-terrain Specification

## Purpose

世界预设 `minecraft:normal`：原版 26.3 主世界的地形、群系和地表方块，和 `levelgen` 直接算的逐方块一致；颜色、雨雪、生物的气候带、模组地物按真正的群系，远景接得上。不含洞穴、含水层、矿、地物和结构。

## Requirements

### Requirement: 原版主世界的方块

预设 `minecraft:normal` 的生成器设置写 `"features": false` 时，生成的每一格 SHALL 等于原版 26.3 主世界地形去掉洞穴、含水层、矿脉、地物、结构以后的方块，经方块对照表换成引擎的方块；默认放地物时，这就是放地物之前的地形，放上去的地物见 `vanilla-features`。海平面以下 SHALL 填水，最底下 SHALL 照原版的规则放基岩。

#### Scenario: 和直接算的一致

- **WHEN** 用种子 12345、生成器设置写 `"features": false`，在平原、沙漠、山地、海边各取一个区块，分别由游戏的生成器生成、由 `levelgen` 直接算整列
- **THEN** 经对照表以后逐方块相同，从 y = −64 到 319

#### Scenario: 基岩底

- **WHEN** 看上面任一区块的最底下
- **THEN** y = −64 整层是基岩，−63 到 −60 有的是基岩有的是石头，−59 往上到地表附近没有基岩

#### Scenario: 和生成次序无关

- **WHEN** 同一片 4×4 个区块，一次按顺序单线程生成，一次倒序、八个线程同时生成
- **THEN** 逐方块相同

### Requirement: 方块对照表

地表规则和噪声设置里出现的每个方块名 SHALL 能对到引擎的方块。深板岩 SHALL 对到石头。引擎没有的方块 SHALL 用表里写的代替方块，表里也没有的 SHALL 写一条含方块名的警告并当作石头。

#### Scenario: 都对得上

- **WHEN** 列出官方 jar 里主世界的噪声设置和地表规则用到的全部方块名
- **THEN** 每个都对到引擎里同名的方块，只有 `minecraft:deepslate` 对到石头

#### Scenario: 不认识的方块

- **WHEN** 对照 `nobody:rock`
- **THEN** 得到石头，有一条警告含 `nobody:rock`

### Requirement: 群系能查到

原版世界里 SHALL 能查任意位置的群系，结果和 `levelgen` 算的一样。群系标签 SHALL 取自官方 jar 和模组 jar。现有两种世界 SHALL 仍按气候带。

#### Scenario: 查群系

- **WHEN** 在种子 12345 的原版世界里查 1000 个散布的位置
- **THEN** 每个都等于 `levelgen` 在那里算的群系

#### Scenario: 执行条件

- **WHEN** 站在平原群系里执行 `execute if biome ~ ~ ~ minecraft:plains`、`#minecraft:is_overworld` 和 `minecraft:desert`
- **THEN** 前两个通过，第三个不通过

### Requirement: 群系的颜色

原版世界里草、树叶、水的颜色 SHALL 照 26.3 `Biome.getGrassColor`、`getFoliageColor`、`getWaterColor`：群系写了颜色的用写的，没写的按温度和降水从官方 jar 的颜色图取，沼泽和黑森林有各自的调整。

#### Scenario: 几个群系

- **WHEN** 取平原、沙漠、恶地、暖海的颜色
- **THEN** 平原的草是 `#91bd59`、树叶是 `#77ab2f`；沙漠的草是 `#bfb755`；恶地的草是 `#90814d`、树叶是 `#9e814d`；暖海的水是 `#43d5ee`

#### Scenario: 沼泽的草

- **WHEN** 在沼泽里取 1000 个位置的草色
- **THEN** 只有 `#4c763c` 和 `#6a7039` 两种，两种都有

### Requirement: 群系的天气和生物

原版世界里下雨还是下雪 SHALL 照群系的 `has_precipitation` 和温度，海平面往上 17 格以上按高度降温。自然生成的生物 SHALL 从所在群系自己的名单里挑（见 `biome-spawns`），不按气候带。群系照旧对得到一个气候带，只给按气候带写名单的模组用。

#### Scenario: 雨雪

- **WHEN** 在雪原、平原、沙漠的 y = 70 问正在下的是什么
- **THEN** 依次是雪、雨、什么也不下

#### Scenario: 高处下雪

- **WHEN** 在风袭丘陵（温度 0.2）的 y = 70 和 y = 200 问
- **THEN** 前者是雨，后者是雪

#### Scenario: 每个群系都有气候带

- **WHEN** 列出原版主世界会出现的全部群系
- **THEN** 每个都对到一个气候带，雪原是寒冷，沙漠是干燥，丛林是炎热

### Requirement: 模组地物按真正的群系

`neoforge:add_features`、`neoforge:remove_features` 在原版世界里 SHALL 按群系 id 和标签生效，`height_range` SHALL 用真实的 y，不换算。现有两种世界里 SHALL 不变。

#### Scenario: 只加到一个群系

- **WHEN** `rmc_test_g:marker` 加到 `minecraft:desert`，放置只有 `in_square` 和 `height_range`（`absolute` −40 到 −20）；在原版世界生成一个整个是沙漠的区块和一个整个是平原的区块
- **THEN** 沙漠的有 `marker`，y 在 −40 到 −20 之间；平原的没有

#### Scenario: 按标签

- **WHEN** `rmc_test_g:marker` 加到 `#minecraft:is_ocean`
- **THEN** 海洋区块里有，平原区块里没有

### Requirement: 远景

原版世界 SHALL 有远景，地面高度、水面和真正生成的区块接得上。成片取地面高度时 SHALL 只算地面附近一段的密度，结果和从世界底算到顶的一样。

#### Scenario: 高度接得上

- **WHEN** 在山地 256×256 格里每 4 格取一点，比远景的地面高度和真正生成的列
- **THEN** 高度差的平均值不超过 2 格，海面高度相同

#### Scenario: 有画面

- **WHEN** 在原版世界做一块最粗一级的远景
- **THEN** 有网格，网格里有地面；这一块里有海时也有水

#### Scenario: 只算一段不改结果

- **WHEN** 在平原、海洋、山地和高地各取几片点，间隔从 4 格到 256 格，比成片取的高度和一个个从底算到顶的高度
- **THEN** 每一点都相同

### Requirement: 原版世界的世界出生点

用预设 `minecraft:normal` 新建世界时，世界出生点 SHALL 照原版 26.3 `MinecraftServer.setInitialSpawn`：按噪声设置的 `spawn_target` 找到出生区块，绕着它按原版的次序试 11×11 个区块，每个区块里先 x 后 z 取第一个站得住的位置；都不行就用出生区块中间、y = 64。海底和水里 MUST NOT 算站得住。`minecraft:flat` SHALL 同样找，出生区块是 (0, 0)（`ChunkGenerator.getOrigin` 的默认值）。别的预设 SHALL 沿用原来的规则。

#### Scenario: 出生区块和原版一样

- **WHEN** 对导出的每个种子求出生区块
- **THEN** 和原版 `ChunkGenerator.getOrigin` 给的完全相同

#### Scenario: 世界出生点和原版对得上

- **WHEN** 对导出的每个种子求世界出生点
- **THEN** 和原版在同样去掉洞穴的地形上算的相同；因为地物叠加的次序不同而不一样的种子逐个列在测试里，写明差多少；不放地物时全部相同

#### Scenario: 不在水里

- **WHEN** 取任意几个种子求世界出生点，出生区块周围有陆地
- **THEN** 出生点下面一格顶面是整格的，出生点那一格和上面一格没有液体

#### Scenario: 别的预设不变

- **WHEN** 用真实地球或厚平地新建世界
- **THEN** 没有世界出生点，玩家照原来的规则在原点附近落地

#### Scenario: 超平坦

- **WHEN** 用 `minecraft:flat` 新建世界
- **THEN** 世界出生点是 (0, −60, 0)，存进 `world.json`

### Requirement: 玩家在世界出生点附近落地

有世界出生点的世界里，玩家第一次进入、没有床或床没了时重生，SHALL 照 26.3 `PlayerSpawnFinder.findSpawn` 在世界出生点周围 10 格的方形里找落脚处：从随机一个候选开始、每个候选恰好试一次，取第一个站得住、身体不碰方块也不碰液体的；都不行就在世界出生点那一列往上找到第一个不碰东西的高度。判断 SHALL 用世界里现在的方块。

#### Scenario: 第一次进世界

- **WHEN** 新建一个原版世界，进去以后落地
- **THEN** 玩家离世界出生点水平不超过 11 格，脚下是能站的方块，身体不在方块里也不在液体里

#### Scenario: 没有床重生

- **WHEN** 玩家在远处死了，没有睡过床，点重生
- **THEN** 回到世界出生点附近，不是原点

#### Scenario: 出生点盖了房子

- **WHEN** 世界出生点周围 10 格的地面上都堆满两格高的方块，玩家重生
- **THEN** 玩家站在这些方块上面，不卡在里面

#### Scenario: 四周都是水

- **WHEN** 世界出生点周围 10 格全是水
- **THEN** 玩家落在水面上，不沉在水里

#### Scenario: 头顶是树叶

- **WHEN** 不装模组，世界出生点周围地面上方全是橡树树叶（y = 68 到 70），玩家落地
- **THEN** 玩家站在 y = 71 的树冠顶上

### Requirement: 世界出生点记进存档

世界出生点 SHALL 随世界保存，再打开时用存下来的，不重算。没有记的旧存档 SHALL 照原来的规则。指南针、`/spawn` 和命令的世界重生点 SHALL 指向世界出生点；没有世界出生点的世界里仍指向原点。

#### Scenario: 存了再开

- **WHEN** 原版世界存好再打开
- **THEN** 世界出生点和存之前一样

#### Scenario: 旧存档

- **WHEN** 打开一个没有这一项的原版世界的存档
- **THEN** 能打开，没有世界出生点，玩家在存档里的位置

#### Scenario: 指南针

- **WHEN** 世界出生点在玩家正南，玩家拿着指南针
- **THEN** 指针指向正南，不指向原点
