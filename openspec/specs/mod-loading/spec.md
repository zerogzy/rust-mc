# mod-loading Specification

## Purpose

规定模组怎么定义、怎么列进游戏、启动时检查什么、按什么顺序初始化，让每个功能模组都用同一种方式接入游戏。

## Requirements

### Requirement: 模组 id 的格式

每个模组 MUST 有一个 id，它就是这个模组的命名空间。id 的写法 SHALL 照原版 `net/minecraft/resources/Identifier.java` 的 `isValidNamespace`：不为空，只能由 `a-z`、`0-9`、`_`、`.`、`-` 组成，而且不能是 `..`。启动时检查不通过 SHALL 报错并停止启动，报错里写明是哪个 id、哪里不对。

#### Scenario: 合法的 id 通过检查

- **WHEN** 模组列表里只有一个 id 为 `incontrol` 的模组
- **THEN** 启动检查通过，事件总线建好

#### Scenario: 含原版不允许的字符

- **WHEN** 模组列表里分别有 id 为 `InControl`、`in control`、`a:b`、`a/b` 的模组（每次一个）
- **THEN** 每次启动检查都失败，报错信息里含有那个 id

#### Scenario: 空 id 和 `..`

- **WHEN** 模组列表里有 id 为空字符串或 `..` 的模组
- **THEN** 启动检查失败

#### Scenario: 原版允许的点和横线

- **WHEN** 模组列表里有 id 为 `my_mod.v2-x` 的模组
- **THEN** 启动检查通过

### Requirement: `minecraft` 留给原版

原版内容是底层框架，不是模组。模组的 id MUST NOT 是 `minecraft`。

#### Scenario: 模组用了 minecraft 作 id

- **WHEN** 模组列表里有 id 为 `minecraft` 的模组
- **THEN** 启动检查失败，报错信息里含有 `minecraft`

### Requirement: 模组 id 不重复

同一份模组列表里，两个模组的 id MUST NOT 相同。

#### Scenario: 两个模组同 id

- **WHEN** 模组列表里有两个 id 都是 `dup` 的模组
- **THEN** 启动检查失败，报错信息里含有 `dup`

### Requirement: 依赖排在前面

模组可以声明依赖哪些模组。被依赖的模组 MUST 在列表里，而且排在依赖它的模组前面。

#### Scenario: 依赖在前

- **WHEN** 列表依次是 `base`、`addon`，`addon` 声明依赖 `base`
- **THEN** 启动检查通过

#### Scenario: 依赖在后

- **WHEN** 列表依次是 `addon`、`base`，`addon` 声明依赖 `base`
- **THEN** 启动检查失败，报错信息里同时含有 `addon` 和 `base`

#### Scenario: 依赖不存在

- **WHEN** 列表里只有 `addon`，`addon` 声明依赖 `base`
- **THEN** 启动检查失败，报错信息里同时含有 `addon` 和 `base`

### Requirement: 按列表顺序各初始化一次

启动时 SHALL 按模组列表的顺序调用每个模组的初始化，每个模组只调用一次。模组在初始化时订阅事件，也注册内容（方块、物品、别名、数据附件类型，见 `content-registry`、`mod-attachments`）。所有模组初始化完以后，事件处理器的集合和注册表都固定下来，游戏运行中不再增减。

#### Scenario: 初始化顺序

- **WHEN** 列表依次是 `a`、`b`、`c`，每个模组初始化时把自己的 id 记到同一个记录里
- **THEN** 建好事件总线后，记录依次是 `a`、`b`、`c`，每个 id 只出现一次

#### Scenario: 初始化后处理器不再变化

- **WHEN** 用同一份模组列表建好事件总线，然后触发同一个事件两次
- **THEN** 两次调用到的处理器一样多，顺序也一样

#### Scenario: 初始化时注册的内容在冻结后查得到

- **WHEN** 列表只有 `rmc_test_a`，它在初始化时注册了方块 `widget` 和附件类型 `counter`
- **THEN** 建好以后能查到方块 `rmc_test_a:widget` 和附件类型 `rmc_test_a:counter`

### Requirement: 游戏装载的模组列表

游戏 SHALL 只有一份模组列表，客户端启动时用它建事件总线和注册表。本变更里列表 SHALL 依次含有 `incontrol` 和 `mcwwindows`，而且这份列表能通过启动检查。

#### Scenario: 列表里有 InControl

- **WHEN** 读取游戏的模组列表
- **THEN** 其中有且只有一个 id 为 `incontrol` 的模组

#### Scenario: 列表里有窗户

- **WHEN** 读取游戏的模组列表
- **THEN** 其中有且只有一个 id 为 `mcwwindows` 的模组

#### Scenario: 游戏的列表能通过检查

- **WHEN** 用游戏的模组列表建事件总线
- **THEN** 启动检查通过

### Requirement: 测试时只装一部分模组

客户端 SHALL 接受命令行参数 `--mods <id,id,…>`，只装这些 id 的模组（装的先后不看写的次序），模组目录里别的模组文件、jar 和开关文件不再决定装哪些移植版。模组文件 SHALL 先在模组目录里找，再到可执行文件旁边找 `<id>.dll`；还写在引擎里的不用文件。找不到的、和游戏不是同一次编译的 SHALL 启动失败，报错里含有那个 id。不给这个参数时装哪些见「模组文件决定装哪些」。规格里写"用游戏的模组列表启动"的，都指把那个模组写进 `--mods`；写"默认不装""写进 `--mods` 才装""不带 `--mods` 启动"的，都指模组目录里没有它的模组文件（还写在引擎里的是 jar 和开关文件）。这个参数用于跑分和测试，对照"不装某个模组"时的数字。

#### Scenario: 只装 InControl

- **WHEN** 客户端带 `--mods incontrol` 启动
- **THEN** 注册表里查不到 `mcwwindows:oak_window`，事件总线里有 InControl 的处理器

#### Scenario: 不认识的 id

- **WHEN** 客户端带 `--mods incontrol,nothing_here` 启动
- **THEN** 启动失败，报错信息里含有 `nothing_here`

#### Scenario: 从底层搬出来的默认不装

- **WHEN** 模组目录是空的，不带 `--mods` 启动，再带 `--mods passablefoliage` 启动
- **THEN** 前一次没装 `passablefoliage`，也没装 `carryon`，后一次只装了它

#### Scenario: 照 jar 移植的默认不装

- **WHEN** 模组目录是空的，不带 `--mods` 启动，再把 `modload::PORTS` 的 8 个都写进 `--mods` 启动
- **THEN** 前一次装着的模组是空的，后一次正好装了这 8 个

#### Scenario: 目录里有别的

- **WHEN** 模组目录里有 `mekanism.rmcmod` 和 `trees` 的模组文件，带 `--mods incontrol` 启动
- **THEN** 装的移植版只有 `incontrol`

#### Scenario: 不在游戏列表里的模组文件

- **WHEN** 模组目录里有 id 是 `rmc_test_other` 的模组文件，带 `--mods rmc_test_other` 启动
- **THEN** 装上它

### Requirement: 不装新模组时不变慢

只装和 main 一样的模组（`--mods incontrol`）时，和 main 对照（同一次开机里交替跑，各至少 3 次，比中位数）：挖方块、爆炸、自然生成、随机刻四项基准各自 SHALL NOT 慢超过 2%；客户端跑分的平均帧时间 SHALL NOT 慢超过 2%，1% 低帧 SHALL NOT 比 main 差；启动到标题画面、进世界的时间各自 SHALL NOT 慢超过 5%。

#### Scenario: 四项基准

- **WHEN** 在同一次开机里，本分支和 main 的四项基准程序交替各跑 3 次
- **THEN** 每一项本分支的中位数不超过 main 中位数的 1.02 倍

#### Scenario: 客户端跑分

- **WHEN** 本分支（带 `--mods incontrol`）和 main 的 release 客户端用同一个预设、同一个测试世界交替各跑 3 次跑分
- **THEN** 本分支平均帧时间的中位数不超过 main 的 1.02 倍；1% 低帧时间的中位数不超过 main 的中位数

#### Scenario: 启动和进世界

- **WHEN** 同上，记下每次的启动到标题画面、进世界的时间
- **THEN** 两项本分支的中位数各不超过 main 中位数的 1.05 倍

### Requirement: 装上窗户以后的启动时间

装着全部模组、`run/mods/` 里放着窗户 jar 时，release 客户端启动到标题画面 SHALL 少于 2 秒，进世界 SHALL 少于 1 秒。

#### Scenario: 带窗户启动

- **WHEN** release 客户端装着全部模组、放着窗户 jar，用同一个预设和测试世界跑 3 次
- **THEN** 每次启动到标题画面少于 2000 毫秒，进世界少于 1000 毫秒

### Requirement: 还写在引擎里的老模组默认不装

还没搬成 `mods/<id>` 的老模组 SHALL 有自己的 id 和依赖，和别的模组一样默认不装，模组目录里有它的 jar、开关文件，或者写进 `--mods` 才装。没装时，它的方块和物品 MUST NOT 在注册表里，用到它们的配方 MUST NOT 在规则表里，创造模式物品栏 MUST NOT 有它的页，按键设置里 MUST NOT 有它的按键。

#### Scenario: 默认启动

- **WHEN** 用默认的模组列表启动
- **THEN** 注册表里没有这些模组命名空间的方块和物品，没有空页以外多出来的创造栏页，规则表建得出来，每条配方的产物和原料都在注册表里

#### Scenario: 只装沉浸工程

- **WHEN** 带 `--mods immersiveengineering` 启动
- **THEN** 注册表里有 `immersiveengineering:coke_oven_brick` 之类沉浸工程的方块，没有家具、通用机械的

#### Scenario: 少写了依赖

- **WHEN** 带 `--mods immersivepetroleum` 启动
- **THEN** 启动失败，报错里有 `immersivepetroleum` 和 `immersiveengineering`

#### Scenario: 按键不响应

- **WHEN** 没装枪械和饰品栏，按它们默认用的 R 和 G
- **THEN** 查这两个键绑了哪些动作，都是空的

### Requirement: 少了依赖时写明补什么

要装的模组依赖的模组这次没装时 SHALL 启动失败，报错写明这两个模组的 id 和要补的东西：按目录装的，写模组目录和要放进去的文件；带 `--mods` 的，写要加进 `--mods` 的 id。

#### Scenario: 目录里少一个

- **WHEN** 模组目录里只有 `corn_delight` 的模组文件
- **THEN** 启动失败，报错里有 `corn_delight`、`farmersdelight.dll` 和模组目录

#### Scenario: 命令行少一个

- **WHEN** 带 `--mods real_earth` 启动
- **THEN** 启动失败，报错里有 `real_earth`、`trees` 和 `--mods`

### Requirement: 模组文件决定装哪些

可执行文件里 SHALL NOT 有 `mods/` 下模组的代码。不带 `--mods` 启动时，SHALL 装模组目录里的每个模组文件（Windows 上后缀是 `dll`），按文件里写的 id 认，不看文件名；文件拿走后，下次启动 SHALL 不装。同一个模组有两个文件时 SHALL 只装按文件名排在前面的，写一条警告。

还写在引擎里的模组（`world::old::ALL`）SHALL 看原 jar（按 `neoforge.mods.toml` 的 modId 认，几个 `[[mods]]` 和 `META-INF/jarjar/` 里的都算）或开关文件 `<id>.rmcmod`（内容不看，文件名不分大小写）。开关文件写的是别的 id 时 SHALL 写一条含文件名的警告，照常启动；那个 id 有模组文件的，警告里写明要放哪个文件。

#### Scenario: 放了模组文件

- **WHEN** 模组目录里有 `farmersdelight` 和 `trees` 的模组文件，再依次删掉，各启动一次
- **THEN** 装着的依次是两个、只有 `trees`、一个也没有

#### Scenario: 只有原 jar

- **WHEN** 模组目录里只有 modId 是 `farmersdelight` 的 jar
- **THEN** 不装移植版

#### Scenario: 同一个模组两个文件

- **WHEN** `a.dll` 和 `b.dll` 都是 `trees` 的模组文件
- **THEN** 装一个 `trees`，日志里有一条含 `b.dll` 的警告

#### Scenario: 还写在引擎里的

- **WHEN** 模组目录里有 modId 是 `immersiveengineering` 的 jar 和空文件 `Mekanism.RMCMOD`，再依次拿走，各启动一次
- **THEN** 装着的依次是两个、只有 `mekanism`、一个也没有

#### Scenario: 名字和 jar 不同

- **WHEN** 模组目录里有 `cc_system_devices` 的模组文件和 modId 是 `cc_sable_control` 的 jar
- **THEN** 装着 `cc_system_devices`，它从这个 jar 里读资源，桥不跑这个 jar

#### Scenario: 一个 jar 几个模组

- **WHEN** 一个 jar 写了两个 `[[mods]]`，第二个是 `mekanism`；另一个 jar 的 `META-INF/jarjar/` 里带着 modId 是 `immersiveengineering` 的 jar
- **THEN** 装着 `mekanism` 和 `immersiveengineering`

#### Scenario: 空目录

- **WHEN** 模组目录是空的，或者不存在
- **THEN** 一个模组也不装，就是原版

#### Scenario: 开关文件写错了

- **WHEN** 模组目录里有 `nothing_here.rmcmod` 和 `trees.rmcmod`
- **THEN** 照常启动，两个都不装，日志里各有一条警告，后一条写着 `trees.dll`

### Requirement: 模组文件要和游戏同一次编译

模组文件里 SHALL 写着它是给哪一份引擎编的，装进来之前先比。对不上的、不是模组文件的 dll、连着的另一个模组文件不是同一次编译的，SHALL 不装，写一条含文件名和原因的警告，别的模组和游戏照常启动，MUST NOT 崩溃。

#### Scenario: 别的版本的

- **WHEN** 模组目录里有给另一份引擎编的 `trees.dll` 和对得上的 `jei.dll`
- **THEN** 只装 `jei`，日志里有一条含 `trees.dll` 的警告

#### Scenario: 不是模组文件

- **WHEN** 模组目录里有别的程序的 dll，和一个截断了的模组文件
- **THEN** 都不装，日志里各有一条警告

#### Scenario: 连着的模组文件是别的版本的

- **WHEN** `corn_delight.dll` 编的时候连着的 `farmersdelight.dll` 不是目录里的这一份
- **THEN** 只装 `farmersdelight`，日志里有一条同时含两个文件名的警告
