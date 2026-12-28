## REMOVED Requirements

### Requirement: 模组目录决定装哪些

**Reason**: 移植版不再编在程序里，装不装由模组文件定，不再由原 jar 和开关文件定。
**Migration**: 见「模组文件决定装哪些」。原来放原 jar 或 `<id>.rmcmod` 的，换成放 `<id>.dll`；还写在引擎里的四个不变。

## ADDED Requirements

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

## MODIFIED Requirements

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
