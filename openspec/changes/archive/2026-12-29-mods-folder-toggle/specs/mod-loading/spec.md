## ADDED Requirements

### Requirement: 模组目录决定装哪些

不带 `--mods` 启动时，SHALL 按模组目录里的文件装游戏模组列表里的模组：有它的原 jar（按 `neoforge.mods.toml` 的 modId 认，不管版本），或者有开关文件 `<id>.rmcmod`（内容不看，文件名不分大小写）。jar 里的每个 modId 都算，包括几个 `[[mods]]` 和 `META-INF/jarjar/` 里带的 jar。移植版的 id 和 jar 的 modId 不同的 SHALL 也认得。文件拿走后，下次启动 SHALL 不装。开关文件的 id 不在列表里时 SHALL 写一条含文件名的警告，照常启动。

#### Scenario: 放了原 jar

- **WHEN** 模组目录里有 modId 是 `farmersdelight` 的 jar，再拿走它，各启动一次
- **THEN** 前一次装着 `farmersdelight`，后一次没有

#### Scenario: 放了开关文件

- **WHEN** 模组目录里有空文件 `trees.rmcmod`，再删掉它，各启动一次
- **THEN** 前一次装着 `trees`，后一次没有

#### Scenario: 名字和 jar 不同

- **WHEN** 模组目录里有 modId 是 `cc_sable_control` 的 jar
- **THEN** 装着 `cc_system_devices`

#### Scenario: 一个 jar 几个模组

- **WHEN** 一个 jar 写了两个 `[[mods]]`，第二个是 `curios`；另一个 jar 的 `META-INF/jarjar/` 里带着 modId 是 `jei` 的 jar
- **THEN** 装着 `curios` 和 `jei`

#### Scenario: 空目录

- **WHEN** 模组目录是空的，或者不存在
- **THEN** 一个模组也不装，就是原版

#### Scenario: 开关文件写错了

- **WHEN** 模组目录里有 `nothing_here.rmcmod`
- **THEN** 照常启动，日志里有一条含 `nothing_here.rmcmod` 的警告

### Requirement: 少了依赖时写明补什么

要装的模组依赖的模组这次没装时 SHALL 启动失败，报错写明这两个模组的 id 和要补的东西：按目录装的，写模组目录和要放进去的文件；带 `--mods` 的，写要加进 `--mods` 的 id。

#### Scenario: 目录里少一个

- **WHEN** 模组目录里只有 `corn_delight` 的 jar
- **THEN** 启动失败，报错里有 `corn_delight`、`farmersdelight`、`farmersdelight.rmcmod` 和模组目录

#### Scenario: 命令行少一个

- **WHEN** 带 `--mods real_earth` 启动
- **THEN** 启动失败，报错里有 `real_earth`、`trees` 和 `--mods`

## MODIFIED Requirements

### Requirement: 测试时只装一部分模组

客户端 SHALL 接受命令行参数 `--mods <id,id,…>`，只装列表里这些 id 的模组（顺序仍按游戏的模组列表），模组目录里的 jar 和开关文件不再决定装哪些移植版；给了列表里没有的 id SHALL 启动失败，报错里含有那个 id。不给这个参数时装哪些见「模组目录决定装哪些」：从底层搬出来的（`modlist::OPTIONAL`）和照 jar 移植的（`modlist::PORTS`）都 SHALL 默认不装。规格里写"用游戏的模组列表启动"的，都指把那个模组写进 `--mods`；写"默认不装""写进 `--mods` 才装""不带 `--mods` 启动"的，都指模组目录里没有它的 jar 和开关文件。这个参数用于装模组，也用于跑分和测试，对照"不装某个模组"时的数字。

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

- **WHEN** 模组目录是空的，不带 `--mods` 启动，再把 `modlist::PORTS` 的 8 个都写进 `--mods` 启动
- **THEN** 前一次装着的模组是空的，后一次正好装了这 8 个

#### Scenario: 目录里有别的

- **WHEN** 模组目录里有 `farmersdelight` 的 jar 和 `trees.rmcmod`，带 `--mods incontrol` 启动
- **THEN** 装的移植版只有 `incontrol`

### Requirement: 还写在引擎里的老模组默认不装

还没搬成 `mods/<id>` 的老模组 SHALL 在模组列表里有自己的 id 和依赖，和别的模组一样默认不装，模组目录里有它的 jar、开关文件，或者写进 `--mods` 才装。没装时，它的方块和物品 MUST NOT 在注册表里，用到它们的配方 MUST NOT 在规则表里，创造模式物品栏 MUST NOT 有它的页，按键设置里 MUST NOT 有它的按键。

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
