## REMOVED Requirements

### Requirement: help 命令
**Reason**: FTB 指令搬成模组，`/help` 里不再有写死的一段。
**Migration**: 见「help 列出能用的指令」。

## ADDED Requirements

### Requirement: help 列出能用的指令

照 26.3 `HelpCommand`，谁都能用。不带参数时 SHALL 给出执行者有权限的每条命令的用法，一行一条，前面有 `/`，返回条数；次序是原版的（按原版注册的次序）、模组的。带命令时 SHALL 给出从那里往下的各种用法；没有这条命令或没有权限时报 `commands.help.failed`。用法文字照 `CommandDispatcher.getSmartUsage`：只有一个子节点就接着写，有几个就写成 `(a|b)`，能在这里结束时子节点加方括号。

#### Scenario: 只列有权限的
- **WHEN** 0 级的执行者执行 `help`
- **THEN** 有 `/help [<command>]`、`/list [uuids]`、`/me <action>`，没有 `setblock`、`gamemode` 开头的行，返回值等于行数

#### Scenario: 一条命令的用法
- **WHEN** 4 级的执行者执行 `help list`
- **THEN** 反馈是一行 `/list [uuids]`，返回 1

#### Scenario: 没有这条命令
- **WHEN** 执行 `help nosuch`
- **THEN** 报 `commands.help.failed`

#### Scenario: 没有权限的命令
- **WHEN** 0 级的执行者执行 `help setblock`
- **THEN** 报 `commands.help.failed`

#### Scenario: 聊天栏里有模组的
- **WHEN** 允许作弊的世界里装了注册 `/rmctest` 的模组，玩家发 `/help`
- **THEN** 依次有 `/setblock`、`/rmctest` 开头的行，没有 `/heal` 开头的行

#### Scenario: 不允许作弊时
- **WHEN** 不允许作弊的世界里，玩家发 `/help`
- **THEN** 有 `/help`、`/list` 开头的行，没有 `/setblock` 开头的行

