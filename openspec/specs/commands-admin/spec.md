# commands-admin Specification

## Purpose

管理服务器的命令：封禁、解封、管理员、踢人、白名单、存盘、停服、空闲时限、转服。规定它们在哪里注册、要几级权限、反馈和返回值（照原版 26.3），怎么告诉其他管理员，按名字怎么找到玩家，以及专用服务器的控制台怎么执行命令。

## Requirements

### Requirement: 在哪里注册

`ban`、`ban-ip`、`banlist`、`pardon`、`pardon-ip`、`op`、`deop`、`whitelist`、`save-all`、`save-off`、`save-on`、`stop`、`setidletimeout`、`transfer` SHALL 只在专用服务器的命令树里，`kick` 两边都有。`save-all`、`save-off`、`save-on`、`stop` 要 4 级，其余要 3 级。

#### Scenario: 单人没有

- **WHEN** 单人游戏的命令树以 4 级执行 `ban Player`、`stop`
- **THEN** 报 `command.unknown.command`

#### Scenario: 权限等级

- **WHEN** 专用服务器的命令树，分别看 2 级、3 级、4 级有哪些命令
- **THEN** 2 级一条都没有，3 级有 `ban`、`kick`、`whitelist` 等 11 条，4 级 15 条全有

#### Scenario: 不是管理员的玩家

- **WHEN** Alice 不是管理员，发命令 `ban Bob`
- **THEN** 她收到 `command.unknown.command`，Bob 没有被封

#### Scenario: 管理员玩家

- **WHEN** Alice 是 4 级管理员，发命令 `ban Bob`
- **THEN** Bob 被封，封禁的来源是 `Alice`，她收到 `commands.ban.success`

#### Scenario: 等级不够

- **WHEN** Alice 是 3 级管理员，发命令 `stop`
- **THEN** 她收到 `command.unknown.command`，服务器照常运行

### Requirement: ban 命令

`ban <玩家> [原因]` SHALL 把还没封的写进 `banned-players.json`，踢掉在线的，返回封了几个。

#### Scenario: 封禁在线的人

- **WHEN** Alice 在线，控制台执行 `ban Alice 刷屏`
- **THEN** 输出里有 Alice 和"刷屏"；文件里有她的 UUID、名字、来源 `Server`、期限 `forever`、原因"刷屏"；她被断开，原因是 `multiplayer.disconnect.banned`；再登录被拒，原因里有"刷屏"

#### Scenario: 不写原因

- **WHEN** 控制台执行 `ban Alice`
- **THEN** 文件里没有 `reason`，`banlist` 列出的原因是默认的那句

#### Scenario: 已经封了

- **WHEN** Alice 已经被封，管理员 Bob 再发 `ban Alice`
- **THEN** 他收到 `commands.ban.failed`，文件不变

#### Scenario: 选择器

- **WHEN** Alice、Bob 在线，控制台执行 `ban @a`
- **THEN** 两人都被封、被断开

#### Scenario: 能选到非玩家的选择器

- **WHEN** 控制台执行 `ban @e`
- **THEN** 报 `argument.player.entities`，没有人被封

### Requirement: ban-ip 命令

`ban-ip <地址或在线玩家> [原因]` SHALL 封 IP，踢掉从那里进来的人，返回踢了几个。

#### Scenario: 按地址

- **WHEN** Alice、Bob 从 127.0.0.1 在线，控制台执行 `ban-ip 127.0.0.1 滥用`
- **THEN** 文件里有 `127.0.0.1` 和"滥用"；两人都被断开，原因是 `multiplayer.disconnect.ip_banned`；输出说影响了 2 人并列出名字

#### Scenario: 按玩家

- **WHEN** Alice 在线，控制台执行 `ban-ip alice`
- **THEN** 封的是她的地址，她被断开

#### Scenario: 不是地址也没有这个玩家

- **WHEN** 管理员 Bob 发 `ban-ip nobody`
- **THEN** 他收到 `commands.banip.invalid`

#### Scenario: 已经封了

- **WHEN** `10.0.0.1` 已经被封，管理员 Bob 发 `ban-ip 10.0.0.1`
- **THEN** 他收到 `commands.banip.failed`

### Requirement: banlist 命令

`banlist [ips|players]` SHALL 列出封禁，返回条数；不写参数时先列玩家再列 IP。

#### Scenario: 空的

- **WHEN** 管理员 Bob 发 `banlist`，一条封禁也没有
- **THEN** 他收到 `commands.banlist.none`

#### Scenario: 列出来

- **WHEN** 封了玩家 Alice（原因"刷屏"）和 `10.0.0.1`，管理员 Bob 依次发 `banlist`、`banlist players`、`banlist ips`
- **THEN** 三次的 `commands.banlist.list` 里的个数是 2、1、1，后面每条一行 `commands.banlist.entry`，参数是名字或地址、来源、原因

#### Scenario: 多余的参数

- **WHEN** 管理员 Bob 发 `banlist nothing`
- **THEN** 他收到 `command.unknown.argument`

### Requirement: pardon 和 pardon-ip 命令

`pardon <玩家>` SHALL 解封玩家并返回解了几个，`pardon-ip <地址>` SHALL 解封 IP。

#### Scenario: 解封玩家

- **WHEN** Alice 被封着，控制台执行 `pardon Alice`
- **THEN** 她不在 `banned-players.json` 里了，能登录

#### Scenario: 没有封

- **WHEN** 管理员 Bob 发 `pardon Alice`，她没有被封
- **THEN** 他收到 `commands.pardon.failed`

#### Scenario: 解封 IP

- **WHEN** `10.0.0.1` 被封着，管理员 Bob 发 `pardon-ip 10.0.0.1`
- **THEN** 他收到 `commands.pardonip.success`，文件里没有它了

#### Scenario: 解封 IP 失败

- **WHEN** 管理员 Bob 依次发 `pardon-ip nobody`、`pardon-ip 10.0.0.2`（没有封）
- **THEN** 他依次收到 `commands.pardonip.invalid`、`commands.pardonip.failed`

### Requirement: op 和 deop 命令

`op <玩家>` SHALL 给 `op-permission-level` 那一级的权限，`deop <玩家>` SHALL 收回；都当场生效、存盘，返回改了几个，并把新等级告诉本人。

#### Scenario: 升成管理员

- **WHEN** `op-permission-level=3`，Alice 在线，控制台执行 `op Alice`
- **THEN** `ops.json` 里她的 `level` 是 3；她收到事件号 27 的 `entity_event`；她能执行 `banlist`

#### Scenario: 已经是管理员

- **WHEN** 管理员 Bob 发 `op Bob`
- **THEN** 他收到 `commands.op.failed`

#### Scenario: 收回

- **WHEN** Alice 是在线的管理员，控制台执行 `deop Alice`
- **THEN** 她不在 `ops.json` 里了，收到事件号 24 的 `entity_event`，再发 `banlist` 收到 `command.unknown.command`

#### Scenario: 本来就不是

- **WHEN** 管理员 Bob 发 `deop Alice`，她不是管理员
- **THEN** 他收到 `commands.deop.failed`

### Requirement: kick 命令

`kick <玩家> [原因]` SHALL 断开选中的在线玩家，返回踢了几个。选择器的条件照 `commands-core`「命令够得着每个在线的玩家」。

#### Scenario: 带原因

- **WHEN** Alice、Bob 在线，控制台执行 `kick Alice 休息一下`
- **THEN** 她被断开，原因是"休息一下"；Bob 还在线

#### Scenario: 不写原因

- **WHEN** Alice 在线，控制台执行 `kick alice`
- **THEN** 她被断开，原因是 `multiplayer.disconnect.kicked`

#### Scenario: 不在线

- **WHEN** 管理员 Bob 发 `kick Alice`，她不在线
- **THEN** 他收到 `argument.entity.notfound.player`

#### Scenario: 单人游戏

- **WHEN** 单人游戏里以 3 级执行 `kick @s`
- **THEN** 报 `commands.kick.singleplayer.failed`

#### Scenario: 要看位置的条件

- **WHEN** Alice、Bob 在线，相隔 100 格，管理员 Bob 发 `kick @a[distance=1..]`
- **THEN** Alice 被断开，Bob 还在线

### Requirement: whitelist 命令

`whitelist on|off|list|add|remove|reload` SHALL 管白名单。`on`、`off` 写回 `server.properties`。`enforce-whitelist=true` 而且白名单开着时，`on`、`remove`、`reload` 和 `deop` 之后 SHALL 踢掉不在名单里的在线玩家。

#### Scenario: 开和关

- **WHEN** 白名单关着，管理员 Bob 依次发 `whitelist on`、`whitelist on`、`whitelist off`、`whitelist off`
- **THEN** 他依次收到 `commands.whitelist.enabled`、`commands.whitelist.alreadyOn`、`commands.whitelist.disabled`、`commands.whitelist.alreadyOff`；第一次以后文件里是 `white-list=true`，最后是 `white-list=false`

#### Scenario: 加人和去掉

- **WHEN** 在线的管理员 Bob 依次发 `whitelist add Bob`、`whitelist add Bob`、`whitelist list`、`whitelist remove Bob`、`whitelist remove Bob`、`whitelist list`
- **THEN** 他依次收到 `commands.whitelist.add.success`、`commands.whitelist.add.failed`、`commands.whitelist.list`（1 个，Bob）、`commands.whitelist.remove.success`、`commands.whitelist.remove.failed`、`commands.whitelist.none`

#### Scenario: 重新读文件

- **WHEN** 服务器开着，在外面把 Alice 写进 `whitelist.json`，控制台执行 `whitelist reload`
- **THEN** 白名单开着时她能登录

#### Scenario: 强制执行

- **WHEN** `enforce-whitelist=true`，白名单关着，Alice 在线、不在名单里，控制台执行 `whitelist on`
- **THEN** 她被断开，原因是 `multiplayer.disconnect.not_whitelisted`

#### Scenario: 不强制执行

- **WHEN** `enforce-whitelist=false`，其余同上
- **THEN** 她还在线

### Requirement: 存盘的命令

`save-all [flush]` SHALL 把服务器的数据存盘；`save-off`、`save-on` SHALL 关和开自动存盘。

#### Scenario: 存盘

- **WHEN** 删掉 `whitelist.json` 后，管理员 Bob 发 `save-all`
- **THEN** 他依次收到 `commands.save.saving`、`commands.save.success`，文件又有了；`save-all flush` 也一样

#### Scenario: 存不了

- **WHEN** `whitelist.json` 的位置上是一个目录，管理员 Bob 发 `save-all`
- **THEN** 他收到 `commands.save.saving`，然后是 `commands.save.failed`

#### Scenario: 关和开自动存盘

- **WHEN** 管理员 Bob 依次发 `save-on`、`save-off`、`save-off`、`save-on`
- **THEN** 他依次收到 `commands.save.alreadyOn`、`commands.save.disabled`、`commands.save.alreadyOff`、`commands.save.enabled`

### Requirement: stop 命令

`stop` SHALL 正常关掉服务器。

#### Scenario: 玩家停服

- **WHEN** 4 级管理员 Alice 发 `stop`
- **THEN** 她收到 `commands.stop.stopping`，然后被断开，原因是 `multiplayer.disconnect.server_shutdown`；服务器停止运行

#### Scenario: 多写了参数

- **WHEN** 控制台执行 `stop now`
- **THEN** 输出一行报错，服务器照常运行

### Requirement: setidletimeout 命令

`setidletimeout <分钟>` SHALL 改空闲多久踢人，当场生效并写回 `player-idle-timeout`，返回分钟数；0 是不踢。

#### Scenario: 设置和取消

- **WHEN** 管理员 Bob 依次发 `setidletimeout 5`、`setidletimeout 0`
- **THEN** 他依次收到 `commands.setidletimeout.success`（参数 5）、`commands.setidletimeout.success.disabled`；文件里先是 `player-idle-timeout=5`，再是 0

#### Scenario: 取消后不再踢

- **WHEN** 空闲时限是 1 秒，控制台执行 `setidletimeout 0` 后，Alice 进来 3 秒什么也不发
- **THEN** 她还在线

#### Scenario: 负数

- **WHEN** 管理员 Bob 发 `setidletimeout -1`
- **THEN** 他收到 `argument.integer.low`

### Requirement: transfer 命令

`transfer <主机> [端口] [玩家]` SHALL 给选中的玩家发 `transfer` 包，返回发了几个；端口默认 25565，不写玩家时是执行者自己。

#### Scenario: 转走别人

- **WHEN** Alice、Bob 在线，控制台执行 `transfer example.com 25570 Alice`
- **THEN** 只有 Alice 收到 `transfer` 包，主机 `example.com`、端口 25570

#### Scenario: 转走自己

- **WHEN** 管理员 Alice 发 `transfer example.com`
- **THEN** 她收到 `commands.transfer.success.single` 和端口 25565 的 `transfer` 包

#### Scenario: 转走几个

- **WHEN** Alice、Bob 在线，管理员 Bob 发 `transfer example.com 25565 @a`
- **THEN** 两人都收到包，他收到 `commands.transfer.success.multiple`，个数是 2

#### Scenario: 控制台没写玩家

- **WHEN** 控制台执行 `transfer example.com`
- **THEN** 输出一行报错，说要由玩家执行

### Requirement: 告诉其他管理员

管理命令成功时，SHALL 给除执行者外在线的管理员发 `chat.type.admin`，参数是执行者的名字和那句反馈；`banlist`、`whitelist list` 和 `save-all` 的开头一句不发。

#### Scenario: 控制台执行

- **WHEN** 管理员 Alice 和普通玩家 Bob 在线，控制台执行 `ban Carol`
- **THEN** Alice 收到 `chat.type.admin`，参数是 `Server` 和 `commands.ban.success`；Bob 没有收到

#### Scenario: 玩家执行

- **WHEN** 管理员 Alice、Dave 在线，Alice 发 `ban Carol`
- **THEN** Dave 收到 `chat.type.admin`，第一个参数是 Alice；Alice 只收到 `commands.ban.success`；服务器日志里有一行说 Alice 做了这件事

#### Scenario: 关掉控制台通知

- **WHEN** `broadcast-console-to-ops=false`，管理员 Alice 在线，控制台执行 `ban Carol`
- **THEN** Alice 没有收到 `chat.type.admin`

### Requirement: 按名字找玩家

管理命令按名字找玩家时，SHALL 先看名字缓存 `usercache.json`，再问账号服务器；没有配账号服务器时 SHALL 用离线 UUID。名字不分大小写。

#### Scenario: 进来过的人

- **WHEN** 离线模式，Alice 进来又离开，重启服务器，控制台执行 `ban ALICE`
- **THEN** 封的是她的 UUID，名字写成 `Alice`，她进不来

#### Scenario: 账号服务器上的人

- **WHEN** 配了账号服务器，角色 Alice 没有进来过，控制台执行 `whitelist add Alice`
- **THEN** `whitelist.json` 里是账号服务器给的 UUID，她能登录

#### Scenario: 账号服务器上没有

- **WHEN** 配了账号服务器，控制台执行 `ban Nobody`
- **THEN** 输出一行说没有这个玩家，没有人被封

### Requirement: 控制台执行命令

专用服务器的控制台 SHALL 以 4 级执行命令，开头的 `/` 可有可无，输出用中文。要用到世界的命令 SHALL 作用在服务器开着的世界上。

#### Scenario: 开头的斜杠

- **WHEN** Alice 在线，控制台依次执行 `/list`、`list`
- **THEN** 两次的输出一样，里面有 1 和 Alice

#### Scenario: 用到世界的命令

- **WHEN** 控制台执行 `time set 1000`
- **THEN** 世界时间变成 1000，输出一行，里面有 1000

#### Scenario: 说给所有人的话

- **WHEN** Alice、Bob 在线，控制台执行 `say 你好`
- **THEN** 两人都收到一行，里面有 `你好`；日志里也有

#### Scenario: 写错了

- **WHEN** 控制台执行 `ban`
- **THEN** 输出一行报错，指出错在哪里
