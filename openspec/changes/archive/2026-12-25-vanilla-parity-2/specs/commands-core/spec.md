# Spec Delta

## ADDED Requirements

### Requirement: 允许作弊

每个世界 SHALL 记着允不允许作弊（照 `LevelSettings.allowCommands`）。单人游戏里，允许时玩家的命令权限 SHALL 是最高一级，不允许时 SHALL 是 0 级；原版命令和模组指令的执行、补全都看它。权限不够的命令 SHALL 当作没有：报 `command.unknown.command`，补全里不列。引擎写死的指令不看它。这一项 SHALL 写进存档；存档里没有时，按存档里玩家的游戏模式定：创造是允许，其余是不允许。

#### Scenario: 不允许时执行

- **WHEN** 不允许作弊的世界里，玩家发 `/setblock 0 70 0 stone`
- **THEN** 聊天栏出现 `command.unknown.command` 和指出位置的一行，都是红字，世界没有变

#### Scenario: 不允许时的补全

- **WHEN** 不允许作弊的世界里，对空的命令求补全
- **THEN** 没有 `setblock`、`gamemode`，有 0 级就能用的 `random`

#### Scenario: 不允许时的模组指令

- **WHEN** 模组注册了一条要 2 级、一条要 0 级的指令，玩家在不允许作弊的世界里各发一次
- **THEN** 前一条报 `command.unknown.command`，后一条照常执行

#### Scenario: 生存世界允许作弊

- **WHEN** 新建生存世界时打开了开关，进去发 `/setblock 0 70 0 stone`
- **THEN** 方块变成石头

#### Scenario: 存了再读

- **WHEN** 新建一个允许作弊的生存世界和一个不允许作弊的创造世界，各自保存、关掉、再打开
- **THEN** 前一个仍然允许，后一个仍然不允许

#### Scenario: 旧存档

- **WHEN** 打开没有这一项的旧存档，一个玩家是创造模式，一个是生存模式
- **THEN** 前一个允许，后一个不允许

### Requirement: 新建世界的作弊开关

新建世界界面的游戏页 SHALL 有“允许作弊”开关（`selectWorld.allowCommands`），在游戏模式下面。没有动过它时 SHALL 跟着游戏模式：创造是开，生存是关；动过以后 SHALL 不再跟着变。重新创建世界时 SHALL 带上原来那个世界的值。世界列表里，允许作弊的世界 SHALL 标出 `selectWorld.commands`。

#### Scenario: 没动过时跟着游戏模式

- **WHEN** 打开新建世界界面，看开关；再把游戏模式点成创造，再看
- **THEN** 先是关，后是开

#### Scenario: 动过以后不跟

- **WHEN** 生存模式下点一次开关，再把游戏模式点成创造、点回生存
- **THEN** 三次看都是开

#### Scenario: 建出来的世界

- **WHEN** 生存模式下点一次开关，点“创建新的世界”
- **THEN** 新世界是生存模式，允许作弊

#### Scenario: 重新创建

- **WHEN** 选中一个不允许作弊的创造世界，点“重新创建”
- **THEN** 游戏模式是创造，开关是关

#### Scenario: 世界列表

- **WHEN** 列表里有一个允许、一个不允许作弊的世界
- **THEN** 只有允许的那个标出 `selectWorld.commands`
