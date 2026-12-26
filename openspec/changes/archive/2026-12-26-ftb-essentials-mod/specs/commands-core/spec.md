## MODIFIED Requirements

### Requirement: 聊天栏执行原版命令

聊天栏里 `/` 开头的一行，SHALL 先找模组注册的，再找原版命令。反馈和报错的显示方式同模组指令。补全 SHALL 含有原版命令。

#### Scenario: 从聊天栏执行

- **WHEN** 玩家在聊天栏发 `/setblock 0 70 0 stone`
- **THEN** 方块变成石头，聊天栏多一行 `commands.setblock.success` 的文字

#### Scenario: 模组指令优先

- **WHEN** 模组注册了 `/time`，玩家发 `/time`
- **THEN** 调的是模组的执行函数

#### Scenario: 补全含有原版命令

- **WHEN** 打开聊天栏，对空的指令和 `scoreboard` 之后求补全
- **THEN** 前者含有 `setblock`，后者含有 `objectives`、`players`

### Requirement: 允许作弊

每个世界 SHALL 记着允不允许作弊（照 `LevelSettings.allowCommands`）。单人游戏里，允许时玩家的命令权限 SHALL 是最高一级，不允许时 SHALL 是 0 级；原版命令和模组指令的执行、补全都看它。权限不够的命令 SHALL 当作没有：报 `command.unknown.command`，补全里不列。这一项 SHALL 写进存档；存档里没有时，按存档里玩家的游戏模式定：创造是允许，其余是不允许。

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

