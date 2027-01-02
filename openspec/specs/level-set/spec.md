# level-set Specification

## Purpose

规定一局游戏里有哪些世界（维度）、它们每刻怎么轮流走、哪些东西整个服务器共用一份、世界事件怎么触发。照原版 26.3 的 `WorldDimensions`、`MinecraftServer.createLevels`、`ServerLevel.tick`，事件照 NeoForge。

## Requirements

### Requirement: 一局里有哪些世界

开世界时 SHALL 把启用的数据包和模组 jar 里 `data/<命名空间>/dimension/<路径>.json` 声明的维度，和存档（新世界是世界预设）里记着的维度合起来，每个建一个世界；同一个 id 以数据包的为准（照 `WorldDimensions.bake`）。次序 SHALL 是主世界、`minecraft:the_nether`、`minecraft:the_end`，然后是别的，先数据包的后存档的。维度类型写 id 时 SHALL 从官方 jar、模组 jar 和数据包的 `dimension_type` 里找，也可以直接写内容。存档 SHALL 只记预设带的维度和主世界原来的设置，不记数据包加的、盖掉的（照 `WorldGenSettings`）：数据包拿掉以后，下次开世界就没有它加的维度，主世界也回到原来的设置，它们的存档目录留着。写得对、引擎的生成器还建不出地形的维度 SHALL 跳过并写日志（主世界除外，那样世界打不开）。

#### Scenario: 数据包加一个维度

- **WHEN** 数据包里有 `rmc_test:cave`，类型是数据包自己的 `rmc_test:cave`（高度 0 到 127、没有天空光），生成器是 `minecraft:flat`，一层基岩一层石头；用它新建超平坦世界
- **THEN** 有两个世界，次序是 `minecraft:overworld`、`rmc_test:cave`；后一个的 `kind` 高度是 0 到 127、`has_skylight` 是 false，强制加载 (0, 0) 后 y = 0 是基岩、y = 1 是石头、y = 2 是空气

#### Scenario: 次序

- **WHEN** 数据包里有 `rmc_test:b`、`minecraft:the_end`、`minecraft:the_nether`（都用超平坦）
- **THEN** 世界的次序是 `minecraft:overworld`、`minecraft:the_nether`、`minecraft:the_end`、`rmc_test:b`

#### Scenario: 旧世界后来加了数据包

- **WHEN** 建一个没有别的维度的世界，存档；放进有 `rmc_test:cave` 的数据包，再打开
- **THEN** 有 `rmc_test:cave` 这个世界

#### Scenario: 数据包拿掉了

- **WHEN** `rmc_test:cave` 用官方的维度类型 `minecraft:the_nether`，改过方块、存过档；拿掉数据包打开一次、存档，再放回数据包打开
- **THEN** 拿掉时没有 `rmc_test:cave`，它的存档目录还在；放回以后又有了，改过的方块也在

#### Scenario: 盖掉主世界的数据包拿掉了

- **WHEN** 用盖掉 `minecraft:overworld` 的数据包（高度 0 到 127）新建超平坦世界，存过档；拿掉数据包再打开
- **THEN** 有数据包时主世界的维度类型、高度、生成器都是数据包写的；拿掉以后是超平坦预设的，高度 -64 到 319

#### Scenario: 存档里的维度建不出来

- **WHEN** 存档里记着的（模组的预设带的）`rmc_test:gone` 用的生成器 `gone_mod:gen` 没有登记
- **THEN** 世界打得开，没有 `rmc_test:gone`，日志里有一条写着这个 id 和 `gone_mod:gen`；它的存档目录还在

#### Scenario: 数据包里写错了

- **WHEN** 数据包里 `rmc_test:bad` 的维度类型写着不存在的 `rmc_test:none`
- **THEN** 世界打不开，原因里有 `rmc_test:bad` 和 `rmc_test:none`

#### Scenario: 引擎还生成不了的维度

- **WHEN** 模组 jar 里的 `rmc_test:deep` 写得对，生成器是 `minecraft:noise`、设置是引擎还不支持的 `rmc_test:deep`
- **THEN** 世界打得开，没有 `rmc_test:deep`，日志里有一条写着 `rmc_test:deep` 和原因

### Requirement: 每个世界各用各的地形设置

每个世界 SHALL 按自己的生成器设置和维度类型的高度建地形，种子是整个存档的那一个。几个世界用同一个官方 jar 时，读出来的数据 SHALL 只读一次。

#### Scenario: 两个世界的地形

- **WHEN** 主世界是超平坦，`rmc_test:hills` 的生成器是 `minecraft:noise`、设置 `minecraft:overworld`、类型 `minecraft:overworld`，种子 12345
- **THEN** `rmc_test:hills` 的区块 (0, 0) 和同一个种子的 `minecraft:normal` 世界主世界的区块 (0, 0) 逐方块一样；主世界还是超平坦

### Requirement: 几个世界每刻轮流走

每个服务器刻 SHALL 让每个世界按次序各走一遍，方块、生物、掉落物、计划刻、方块实体 SHALL 各是各的，一个世界里发生的事 SHALL NOT 改到别的世界。命令函数、玩家的输入一刻只走一遍。

#### Scenario: 同一个位置互不相干

- **WHEN** 两个世界都强制加载 (0, 0)；在 `rmc_test:cave` 的 (3, 10, 3) 放沙子，主世界的 (3, 10, 3) 是空气
- **THEN** 20 刻以后 `rmc_test:cave` 的沙子落到地上，主世界里没有沙子，也没有下落的方块

#### Scenario: 生物和掉落物

- **WHEN** 在 `rmc_test:cave` 强制加载的区块里放一只猪、扔一叠 5 个圆石，走 100 刻
- **THEN** 猪和圆石都在 `rmc_test:cave` 的名单里，圆石的 `age` 是 100，主世界的名单里没有它们；两个世界的实体没有重号的

#### Scenario: 计划刻

- **WHEN** 在 `rmc_test:cave` 按下一个石头按钮，走 20 刻
- **THEN** 按钮第 20 刻弹起来，和在主世界里按的一样

#### Scenario: 冻结

- **WHEN** `tick freeze` 以后走 40 刻
- **THEN** 两个世界的生物和计划刻都没有动

### Requirement: 整个服务器共用的状态

游戏刻、一天里的时刻、天气、游戏规则、难度、默认游戏模式、刻速 SHALL 整个服务器一份：在哪个世界里改，别的世界下一次走的时候就是新的。游戏刻每个服务器刻 SHALL 只加 1（只有主世界推进，照 `ServerLevel.tickTime`）。世界边界、强制加载的区块 SHALL 每个世界一份。

#### Scenario: 时间只走一遍

- **WHEN** 有三个世界，走 100 刻
- **THEN** 游戏刻加 100，时刻加 100；三个世界的方块看到的游戏刻一样

#### Scenario: 规则在别的世界里改

- **WHEN** 模组在 `rmc_test:cave` 的世界每刻事件里把难度改成困难
- **THEN** 下一刻主世界的 `difficulty` 是困难

#### Scenario: 边界各是各的

- **WHEN** 主世界的边界直径设成 100
- **THEN** `rmc_test:cave` 的边界直径还是默认值

### Requirement: 天气

天气的倒计时 SHALL 共用一份，每个有天气的世界走一刻就减一次（照 `ServerLevel.advanceWeatherCycle`，所以有两个露天的维度时天气换得快一倍）。有天空光、没有顶、不是 `minecraft:the_end` 的世界才有天气（`Level.canHaveWeather`）；没有天气的世界 SHALL 一直不下雨、不打雷，也不减倒计时。雨和雷渐变到哪了，每个世界一份。

#### Scenario: 没有天空的维度

- **WHEN** `rmc_test:cave` 没有天空光，把天气设成下雨 6000 刻，走 200 刻
- **THEN** 主世界在下雨，`rmc_test:cave` 的 `is_raining` 是 false；倒计时剩 5800

#### Scenario: 两个露天的维度

- **WHEN** 另一个维度的类型是 `minecraft:overworld`，雨的倒计时是 6000，走 200 刻
- **THEN** 倒计时剩 5600，两个世界都在下雨

### Requirement: 没人的世界停下来

一个世界里没有玩家、也没有强制加载的区块，连着 300 刻以后，生物、掉落物、方块实体 SHALL 不再走；计划刻、天气、边界照走。有了玩家或强制加载的区块 SHALL 当刻接着走（照 `ServerLevel.tick` 的 `emptyTime`）。

#### Scenario: 停下和接着走

- **WHEN** `rmc_test:cave` 里有一叠圆石，强制加载去掉以后走 400 刻，再强制加载回来走 10 刻
- **THEN** 去掉以后圆石的 `age` 最多加 300；加载回来以后又加了 10

#### Scenario: 主世界有人时不停

- **WHEN** 玩家在主世界，走 400 刻
- **THEN** 他身边那叠圆石的 `age` 加了 400

### Requirement: 世界事件每个世界一次

`LevelLoad` SHALL 在开世界时每个世界触发一次，主世界最先；`LevelSave` 每次存档每个世界一次；`LevelUnload` 关世界时每个世界一次，在最后一次存档以后。`LevelPre`、`LevelTick`、`LevelPost` 每刻每个世界一次，`ServerPre`、`ServerPost` 每刻只有一次。处理器拿到的 `dimension` SHALL 是那个世界的，读写的方块、附件是那个世界的，`server_data` 是共用的那份。

#### Scenario: 开和关

- **WHEN** 有主世界和 `rmc_test:cave`，模组记下每次加载、保存、卸载事件的维度；开世界、存一次、关掉
- **THEN** 加载依次是 `minecraft:overworld`、`rmc_test:cave`；保存每次也是这两个；卸载各一次，排在最后一次保存以后

#### Scenario: 每刻

- **WHEN** 走一刻，模组记下收到的时刻和维度
- **THEN** 依次是 `ServerPre`、主世界的 `LevelPre` 和 `LevelPost`、`rmc_test:cave` 的 `LevelPre` 和 `LevelPost`、`ServerPost`

#### Scenario: 处理器改方块

- **WHEN** 模组在 `rmc_test:cave` 的 `LevelTick` 里把 (0, 5, 0) 写成金块
- **THEN** `rmc_test:cave` 的 (0, 5, 0) 是金块，主世界的 (0, 5, 0) 没有变

### Requirement: 停下的世界里的电脑关掉

方块电脑所在的世界停下来（没人的世界停下来）或者关掉时，这台电脑 SHALL 像区块卸载时一样过时关掉，它排着的任务和声音 SHALL 不留着。

#### Scenario: 世界停下来

- **WHEN** `rmc_test:cave` 里开着一台电脑，去掉强制加载，走 500 刻
- **THEN** 这台电脑不在开着的名单里，排着的任务是空的；主世界的电脑还开着

### Requirement: 是不是超平坦看主世界

发给玩家的 `is_flat` SHALL 看主世界的生成器（照 `ServerLevel.isFlat`），不看玩家所在的世界。

#### Scenario: 主世界是超平坦

- **WHEN** 主世界是超平坦，`rmc_test:hills` 是噪声地形
- **THEN** 两个世界的 `flat` 都是 true
