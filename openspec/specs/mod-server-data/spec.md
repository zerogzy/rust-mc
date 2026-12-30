# mod-server-data Specification

## Purpose

让模组把整个服务器共用的数据（背包的内容、传送点、电脑）挂在服务器上，不跟着某一个世界走，并让模组的代码能问自己在哪个维度。

## Requirements

### Requirement: 挂在服务器上的数据

附件 SHALL 能挂在整个服务器上，注册、默认值、存档写法和挂在世界上的一样。服务器上的和世界上的 SHALL 互不相干。换一个世界走时，服务器上的数据 SHALL 还是同一份。

#### Scenario: 和世界上的互不相干

- **WHEN** 服务器、世界上的 `rmc_test_a:counter` 分别设成 1、2
- **THEN** 分别取到 1、2

#### Scenario: 换一个世界还是同一份

- **WHEN** 在世界甲里把服务器上的 `rmc_test_a:counter` 设成 5、世界上的设成 6，轮到世界乙走
- **THEN** 在乙里服务器上的是 5，世界上的没有

#### Scenario: 处理器读和改

- **WHEN** 右键方块事件的处理器读出服务器上的 `rmc_test_a:counter`，交出设成它加 1 的命令；玩家右键 3 次
- **THEN** 服务器上的 `rmc_test_a:counter` 是 3，世界上没有这个附件

### Requirement: 服务器上的数据随存档保存

给了存档写法的 SHALL 随存档保存，读档后值不变；没给的 SHALL NOT 保存。认不得的附件类型 SHALL 写一条含有那个 id 的警告、跳过，其余照常读。

#### Scenario: 读回来

- **WHEN** 服务器上能存档的 `rmc_test_a:counter` 是 7，没给存档写法的 `rmc_test_a:scratch` 是 9；保存后重新打开
- **THEN** 服务器上的 `rmc_test_a:counter` 是 7，没有 `rmc_test_a:scratch`

#### Scenario: 认不得的

- **WHEN** 上面那个存档用不装 `rmc_test_a` 的模组列表打开
- **THEN** 打开成功，日志里有一条含 `rmc_test_a:counter` 的警告

### Requirement: 共用的模组数据在服务器上

精妙背包的内容、FTB Essentials 的传送点和工具包、方块电脑 SHALL 挂在服务器上：在一个世界里存的，在同一个服务器的另一个世界里 SHALL 读得到。每台电脑 SHALL 只由它所在的世界走刻。

#### Scenario: 背包的内容

- **WHEN** 在世界甲里往一个背包放 5 个石头，轮到世界乙，打开同一个背包
- **THEN** 里面有 5 个石头

#### Scenario: 传送点和工具包

- **WHEN** 在世界甲里 `/setwarp home`、建工具包 `start`，保存后重新打开
- **THEN** 传送点 `home` 和工具包 `start` 都在，记在服务器上，世界上没有

#### Scenario: 别的世界走刻不关这个世界的电脑

- **WHEN** 世界甲的 (0,64,0) 有一台开着的电脑，世界乙同一格是空气、已经加载；乙走一刻
- **THEN** 那台电脑还开着

### Requirement: 模组问得到维度

事件处理器、世界每刻、服务端任务、指令、当场改世界的一步、方块行为拿到的上下文 SHALL 能给出所在世界的维度（26.3 `Level.dimension()`）。

#### Scenario: 每一种上下文

- **WHEN** 世界的维度是 `rmc_test:cave`；测试模组在右键方块、生物生成、世界每刻、服务端任务、一条指令、当场改世界的一步、方块的随机刻里各记下维度，各触发一次
- **THEN** 记下的 7 个都是 `rmc_test:cave`

#### Scenario: 加载、保存、卸载

- **WHEN** 打开世界、保存、关闭，处理器记下事件里那个世界的维度
- **THEN** 三次都是 `minecraft:overworld`
