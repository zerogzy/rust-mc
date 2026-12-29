# content-registry Specification

## Purpose

给方块和物品起 `命名空间:路径` 的全名，规定原版、老模块和模组的内容怎么注册、按什么顺序、什么时候冻结，旧名字怎么经别名找到新名字，以及存档里怎么写名字、旧存档怎么读回来。命名和语义照原版 26.3 的 `Identifier` 和 NeoForge 的注册表。

## Requirements

### Requirement: 名字的写法

方块和物品的名字（下称 id）SHALL 写成 `命名空间:路径`，规则照原版 26.3 `net/minecraft/resources/Identifier.java`：命名空间只能由 `a-z`、`0-9`、`_`、`.`、`-` 组成，不能是 `..`；路径只能由 `a-z`、`0-9`、`_`、`.`、`-`、`/` 组成。解析时 SHALL 在第一个 `:` 处断开；没有 `:`，或者 `:` 在开头时，命名空间是 `minecraft`。不合法的 id SHALL 报错，报错里含有整个 id。

#### Scenario: 带命名空间

- **WHEN** 解析 `mcwwindows:oak_window`
- **THEN** 命名空间是 `mcwwindows`，路径是 `oak_window`

#### Scenario: 不写命名空间

- **WHEN** 分别解析 `stone` 和 `:stone`
- **THEN** 两次都得到 `minecraft:stone`

#### Scenario: 路径里可以有斜杠

- **WHEN** 解析 `minecraft:block/stone`
- **THEN** 命名空间是 `minecraft`，路径是 `block/stone`

#### Scenario: 不合法的 id

- **WHEN** 分别解析 `Stone`、`a:b:c`、`my mod:x`、`..:x`
- **THEN** 每次都报错，报错信息里含有被解析的那个字符串

### Requirement: 模组的内容挂在自己的命名空间下

模组在初始化时注册的方块和物品，SHALL 用这个模组的 id 作命名空间，模组只给出路径。模组 SHALL 能指明另一个命名空间来注册（照 NeoForge `DeferredRegister.create(注册表, 命名空间)`，补原版缺的内容用 `minecraft`）；和已有的全名重复时照「重复注册报错」。同一个方块可以同时注册一个同名的方块物品。路径不合法时 SHALL 启动失败，报错里含有模组 id 和那个路径。

#### Scenario: 注册方块和方块物品

- **WHEN** 模组 `rmc_test_a` 注册方块 `widget`，并给它注册方块物品
- **THEN** 能按 `rmc_test_a:widget` 查到这个方块，也能按 `rmc_test_a:widget` 查到这个物品，物品放下去是这个方块；`minecraft:widget` 查不到

#### Scenario: 路径不合法

- **WHEN** 模组 `rmc_test_a` 注册方块 `Widget`
- **THEN** 启动失败，报错信息里同时含有 `rmc_test_a` 和 `Widget`

#### Scenario: 指明原版的命名空间

- **WHEN** 模组 `rmc_test_a` 指明 `minecraft` 注册物品 `widget`，出来以后再注册物品 `gadget`
- **THEN** 查得到 `minecraft:widget` 和 `rmc_test_a:gadget`，查不到 `rmc_test_a:widget`

#### Scenario: 和原版的物品重名

- **WHEN** 模组 `rmc_test_a` 指明 `minecraft` 注册物品 `diamond`
- **THEN** 启动失败，报错里有 `rmc_test_a` 和 `minecraft:diamond`

### Requirement: 重复注册报错

同一个 id SHALL 只能注册一次。重复注册 SHALL 启动失败，报错里含有这个 id。

#### Scenario: 同一个模组注册两次

- **WHEN** 模组 `rmc_test_a` 两次注册方块 `widget`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:widget`

### Requirement: 注册顺序和编号

注册 SHALL 按这个顺序：原版，再到还没迁成模组的老模块，再按模组列表的顺序注册各个模组。装不装模组、装哪些模组，原版和老模块内容的编号 SHALL 不变。

#### Scenario: 装模组不改原版和老模块的编号

- **WHEN** 分别用空的模组列表和只有 `mcwwindows` 的模组列表建注册表
- **THEN** 两次里 `minecraft:stone`、`minecraft:oak_log[axis=x]`、`immersiveengineering:workbench` 的方块编号各自相同，`minecraft:diamond` 的物品编号相同

#### Scenario: 模组按列表顺序排

- **WHEN** 模组列表依次是 `rmc_test_a`、`rmc_test_b`，各注册一个方块
- **THEN** `rmc_test_a` 那个方块的编号比 `rmc_test_b` 那个小，两个都比 `minecraft:stone` 的编号大

### Requirement: 注册表冻结

所有模组初始化完以后，注册表 SHALL 冻结：游戏运行中方块和物品的集合、编号不再变化。冻结后再建一次注册表 SHALL 报错，报错里写明注册表已经冻结，已经在用的注册表不变。

#### Scenario: 冻结后再建一次

- **WHEN** 用只有 `rmc_test_a` 的模组列表建好注册表，然后再用只有 `rmc_test_b` 的模组列表建一次
- **THEN** 第二次报错，报错信息里含有"冻结"；之后仍能查到 `rmc_test_a` 注册的方块，查不到 `rmc_test_b` 注册的方块

### Requirement: 别名

模组 SHALL 能登记别名：把一个 id 指向另一个 id，照 NeoForge `BaseMappedRegistry#addAlias` / `resolve`。按别名查 SHALL 查到它指向的内容；别名可以连着指，SHALL 一直找到注册过的 id 为止。一个 id 本身注册过时，按它查 SHALL 查到它自己，不看别名。同一个 id 指向两个不同目标、或者别名成环，SHALL 启动失败，报错里含有出问题的 id；同一个 id 重复登记同一个目标、或者指向自己，SHALL 不报错也不起作用。

#### Scenario: 按别名查

- **WHEN** 模组 `rmc_test_a` 注册方块 `widget`，登记别名 `rmc_test_a:old_widget` → `rmc_test_a:widget`
- **THEN** 按 `rmc_test_a:old_widget` 查到的是 `rmc_test_a:widget` 的默认状态

#### Scenario: 连着指

- **WHEN** 登记 `rmc_test_a:x` → `rmc_test_a:y`、`rmc_test_a:y` → `rmc_test_a:widget`，`rmc_test_a:widget` 注册过
- **THEN** 按 `rmc_test_a:x` 查到的是 `rmc_test_a:widget`

#### Scenario: 注册过的 id 优先

- **WHEN** `rmc_test_a:widget` 和 `rmc_test_a:other` 都注册过，又登记别名 `rmc_test_a:widget` → `rmc_test_a:other`
- **THEN** 按 `rmc_test_a:widget` 查到的是 `rmc_test_a:widget`

#### Scenario: 一个别名两个目标

- **WHEN** 登记 `rmc_test_a:x` → `rmc_test_a:y`，又登记 `rmc_test_a:x` → `rmc_test_a:widget`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:x`

#### Scenario: 成环

- **WHEN** 登记 `rmc_test_a:x` → `rmc_test_a:y`，又登记 `rmc_test_a:y` → `rmc_test_a:x`
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:x` 或 `rmc_test_a:y`

#### Scenario: 重复登记同一个目标

- **WHEN** 登记两次 `rmc_test_a:old_widget` → `rmc_test_a:widget`
- **THEN** 启动成功，按 `rmc_test_a:old_widget` 查到 `rmc_test_a:widget`

### Requirement: 按名字查方块状态

按名字查方块时 SHALL 接受 `id` 和 `id[属性=值,…]` 两种写法；没写的属性取默认状态的值。名字解析 SHALL 照「名字的写法」，查找 SHALL 照「别名」。查不到时 SHALL 返回"没有"，不崩。

#### Scenario: 带属性

- **WHEN** 查 `oak_log[axis=x]`
- **THEN** 得到 `minecraft:oak_log` 的 axis 为 x 的状态

#### Scenario: 查不到

- **WHEN** 查 `minecraft:not_a_block`
- **THEN** 得到"没有"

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

### Requirement: 标签按命名空间

方块和物品的标签 SHALL 用 `命名空间:路径` 命名，不写命名空间的当 `minecraft`。

#### Scenario: 原版标签

- **WHEN** 分别查标签 `minecraft:logs` 和 `logs` 里有没有 `minecraft:oak_log`
- **THEN** 两次都有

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

### Requirement: 认不得的名字

读存档时认不得的方块 SHALL 变成空气，认不得的物品 SHALL 丢掉，每个认不得的名字 SHALL 在日志里写一条警告，警告里含有那个名字。存档的其他部分照常读。

#### Scenario: 认不得的方块

- **WHEN** 一个存档的方块名表里有 `minecraft:not_a_block`，用在 (0,64,0)；(1,64,0) 是 `minecraft:stone`
- **THEN** 读完后 (0,64,0) 是空气，(1,64,0) 是石头，日志里有一条含 `minecraft:not_a_block` 的警告

#### Scenario: 模组没装时它的方块

- **WHEN** 用装着 `mcwwindows` 的游戏保存一个放了 `mcwwindows:oak_window` 的世界，再用不装它的模组列表读这个存档
- **THEN** 那一格是空气，日志里有一条含 `mcwwindows:oak_window` 的警告

#### Scenario: 认不得的物品

- **WHEN** 玩家物品栏第 0 格的 id 是 `rmc_test_missing:thing`，第 1 格是 1 个 `minecraft:stone`
- **THEN** 读完后第 0 格是空的，第 1 格是 1 个石头，日志里有一条含 `rmc_test_missing:thing` 的警告

### Requirement: 项目自己做的内容

原版和模组里都没有、本项目自己做的内容 SHALL 用 `rustmc` 命名空间，旧名字 SHALL 登记成别名；为某个模组补的内容 SHALL 由那个模组登记，用它的命名空间。

#### Scenario: 圆枝干

- **WHEN** 查方块 `oak_branch`
- **THEN** 查到的 id 是 `rustmc:oak_branch`
