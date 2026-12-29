# commands-chat Specification

## Purpose

聊天、信息和调试类的原版命令（help、list、me、msg、version、debug、perf、jfr、compute、fetchprofile、datapack），数据包的启用和停用，以及数值提供器。

## Requirements

### Requirement: list 命令

照 `ListPlayersCommand`，谁都能用。`list` SHALL 反馈 `commands.list.players`，参数是在线人数、人数上限（单人是 8）、名单，返回人数；`list uuids` 的名单每人是 `commands.list.nameAndId`（名字、UUID）。

#### Scenario: 单人
- **WHEN** 单人游戏里执行 `list`
- **THEN** 反馈的参数是 1、8、玩家的名字，返回 1

#### Scenario: 带 UUID
- **WHEN** 执行 `list uuids`
- **THEN** 名单里有玩家的名字和 UUID

#### Scenario: 多写了字
- **WHEN** 执行 `list foo`
- **THEN** 报 `command.unknown.argument`

### Requirement: me 命令

照 `EmoteCommands`，谁都能用。SHALL 给所有人一行 `chat.type.emote`（名字、话），返回 1，没有别的反馈。有 2 级时话里的选择器 SHALL 换成名字；不到 2 级时 SHALL 当原文。超过 256 个字 SHALL 报 `argument.message.too_long`。

#### Scenario: 说一句
- **WHEN** 执行 `me 挥挥手`
- **THEN** 聊天栏多一行 `chat.type.emote`，参数是玩家的名字和 `挥挥手`，返回 1

#### Scenario: 有权限时解析选择器
- **WHEN** 2 级的执行者执行 `me 看着 @s`
- **THEN** 话里的 `@s` 变成玩家的名字

#### Scenario: 没有权限时当原文
- **WHEN** 0 级的执行者执行 `me 看着 @s`
- **THEN** 话是 `看着 @s`，没有报错

#### Scenario: 太长
- **WHEN** 话有 257 个字
- **THEN** 报 `argument.message.too_long`，聊天栏没有多出来

### Requirement: msg、tell、w 命令

照 `MsgCommand`，谁都能用，三个名字一样。对每个目标 SHALL 给发送者一行 `commands.message.display.outgoing`（目标、话），给目标一行 `commands.message.display.incoming`（发送者、话），都是灰色；返回目标数。不到 2 级的执行者 SHALL 只能写玩家名，写选择器时报 `argument.entity.selector.not_allowed`。

#### Scenario: 发给自己
- **WHEN** 单人游戏里执行 `msg @s 你好`
- **THEN** 聊天栏先多一行 `commands.message.display.outgoing`、再多一行 `commands.message.display.incoming`，都是灰色，返回 1

#### Scenario: 另外两个名字
- **WHEN** 分别用 `tell`、`w` 执行同样的话
- **THEN** 结果和 `msg` 一样

#### Scenario: 没有这个人
- **WHEN** 执行 `msg Nobody 你好`
- **THEN** 报 `argument.entity.notfound.player`

#### Scenario: 没有权限时不能用选择器
- **WHEN** 0 级的执行者执行 `msg @a 你好`
- **THEN** 报 `argument.entity.selector.not_allowed`

### Requirement: version 命令

照 `VersionCommand`。单人游戏里谁都能用，专用服务器上要 2 级。SHALL 依次给出 `commands.version.header` 和 `id`、`name`、`data`、`series`、`protocol`、`build_time`、`pack.resource`、`pack.data`、`stable.yes` 各一行，内容是原版 26.3 的 `version.json`，返回 1。

#### Scenario: 单人
- **WHEN** 0 级的执行者在单人游戏里执行 `version`
- **THEN** 有 10 行，`id` 是 `26.3`，`data` 是 5023，`protocol` 的参数是 777 和 `0x309`，返回 1

#### Scenario: 专用服务器上没有权限
- **WHEN** 专用服务器上 0 级的执行者执行 `version`
- **THEN** 报 `command.unknown.command`

### Requirement: debug 命令

照 `DebugCommand`，要 3 级。`debug start` SHALL 开始计时，反馈 `commands.debug.started`，返回 0；已经在计时报 `commands.debug.alreadyRunning`。`debug stop` SHALL 反馈 `commands.debug.stopped`（秒、刻数、每秒刻数，小数两位），返回每秒刻数取整；没在计时报 `commands.debug.notRunning`。`debug function` SHALL 执行函数，把执行的每条命令、返回值、调用的函数、错误和反馈按层次写进 `debug` 目录里的 `debug-trace-<日期>.txt`，反馈里写函数的行数；在函数里再用 SHALL 报 `commands.debug.function.noRecursion`，写在 `return run` 后面 SHALL 报 `commands.debug.function.noReturnRun`。

#### Scenario: 开始再停
- **WHEN** 执行 `debug start`，过 20 刻，执行 `debug stop`
- **THEN** 两次的反馈是 `commands.debug.started`、`commands.debug.stopped`，后者的第二个参数是 20

#### Scenario: 重复开始
- **WHEN** 连着执行两次 `debug start`
- **THEN** 第二次报 `commands.debug.alreadyRunning`

#### Scenario: 没开始就停
- **WHEN** 直接执行 `debug stop`
- **THEN** 报 `commands.debug.notRunning`

#### Scenario: 跟踪一个函数
- **WHEN** 函数 `t:a` 有两行：设一个分数、调函数 `t:b`（一行 `say`）；执行 `debug function t:a`
- **THEN** 反馈 `commands.debug.function.success.single`，文件里依次有 `t:a`、设分数的命令和它的返回值、`[F] t:b size=1`、`say` 那条命令，`t:b` 里的比 `t:a` 里的多缩进 4 格

#### Scenario: 函数里不能再跟踪
- **WHEN** 函数按 3 级权限解析（专用服务器的 `function-permission-level`；默认 2 级时这一行解析不了，函数不载入），里面有一行 `debug function t:b`，用 `debug function` 执行它
- **THEN** 文件里有 `commands.debug.function.noRecursion` 的错误

#### Scenario: 没有这个函数
- **WHEN** 执行 `debug function t:nosuch`
- **THEN** 报 `arguments.function.unknown`

### Requirement: perf 命令只在专用服务器有

照 `Commands` 的注册条件和 `PerfCommand`，要 4 级。单人游戏里 SHALL 没有这条命令，补全和 `help` 也不列。专用服务器上 `perf start` SHALL 开始记录，反馈 `commands.perf.started`，10 秒后自动停；已经在记录报 `commands.perf.alreadyRunning`；`perf stop` 提前停；没在记录报 `commands.perf.notRunning`。停下时 SHALL 反馈 `commands.perf.stopped` 和 `commands.perf.reportSaved`，报告是 `debug/profiling` 里的一个 zip。

#### Scenario: 单人里没有
- **WHEN** 单人游戏里执行 `perf start`
- **THEN** 报 `command.unknown.command`，补全里没有 `perf`

#### Scenario: 专用服务器上自动停
- **WHEN** 专用服务器上执行 `perf start`，过 200 刻
- **THEN** 依次有 `commands.perf.started`、`commands.perf.stopped`、`commands.perf.reportSaved`，那个 zip 文件存在、能打开

#### Scenario: 没开始就停
- **WHEN** 专用服务器上直接执行 `perf stop`
- **THEN** 报 `commands.perf.notRunning`

### Requirement: jfr 命令

照 `JfrCommand`，要 4 级。程序不在 JVM 上，录制开不起来：`jfr start` SHALL 报 `commands.jfr.start.failed`，`jfr stop` SHALL 报 `commands.jfr.dump.failed`。

#### Scenario: 开始
- **WHEN** 执行 `jfr start`
- **THEN** 报 `commands.jfr.start.failed`

#### Scenario: 停
- **WHEN** 执行 `jfr stop`
- **THEN** 报 `commands.jfr.dump.failed`

### Requirement: fetchprofile 命令

照 `FetchProfileCommand`，要 2 级。`fetchprofile entity <实体>` 选到玩家 SHALL 反馈 `commands.fetchprofile.entity.success`、返回 1，不是玩家报 `commands.fetchprofile.no_profile`。`name <名字>`、`id <UUID>` SHALL 返回 1，然后给一行查不到的 `commands.fetchprofile.name.failure`、`commands.fetchprofile.id.failure`；SHALL NOT 发网络请求。

#### Scenario: 自己的档案
- **WHEN** 执行 `fetchprofile entity @s`
- **THEN** 反馈 `commands.fetchprofile.entity.success`，返回 1

#### Scenario: 不是玩家
- **WHEN** 对一头猪执行 `fetchprofile entity`
- **THEN** 报 `commands.fetchprofile.no_profile`

#### Scenario: 按名字查不到
- **WHEN** 执行 `fetchprofile name Somebody`
- **THEN** 返回 1，聊天栏有一行 `commands.fetchprofile.name.failure`，参数是 `Somebody`

#### Scenario: 编号写错
- **WHEN** 执行 `fetchprofile id xyz`
- **THEN** 报 `argument.uuid.invalid`

### Requirement: compute 命令

照 `ComputeCommand`，要 2 级。`compute default|block <位置>|entity <目标>` 后面接 `float <提供器> [倍数]` 或 `integer <提供器>`。提供器 SHALL 能写名字，也能直接写内容；先当名字读，所以单写一个 `7` 是名字 `minecraft:7`。整数的返回值是结果；浮点的返回值是结果乘倍数（默认 1）往下取整，和原来的数相等时反馈 `exact`，否则 `rounded`；算不出来反馈 `invalid`、返回 0。写名字时键是 `command.compute.result.named.*`，写内容时是 `command.compute.result.unnamed.*`。

#### Scenario: 直接写整数
- **WHEN** 执行 `compute default integer {type:"minecraft:constant",value:7}` 和 `compute default integer +7`
- **THEN** 都反馈 `command.compute.result.unnamed.exact`，返回 7

#### Scenario: 单写一个数是名字
- **WHEN** 执行 `compute default integer 7`
- **THEN** 报 `argument.resource_or_id.no_such_element`，参数是 `minecraft:7` 和 `minecraft:context_int_provider`

#### Scenario: 浮点取整
- **WHEN** 浮点提供器是 2.5，不写倍数算一次、倍数写 2 算一次；提供器是 3，不写倍数算一次
- **THEN** 前两次反馈 `rounded`、返回 2 和 5（比的是没乘倍数的数），第三次反馈 `exact`、返回 3

#### Scenario: 写名字
- **WHEN** 数据包有整数提供器 `t:n` 是 3 加 4，执行 `compute default integer t:n`
- **THEN** 反馈 `command.compute.result.named.exact`，返回 7

#### Scenario: 算不出来
- **WHEN** 整数提供器是 1 除以 0
- **THEN** 反馈 `command.compute.result.unnamed.invalid`，返回 0

#### Scenario: 没有这个名字
- **WHEN** 执行 `compute default integer t:nosuch`
- **THEN** 报 `argument.resource_or_id.no_such_element`

#### Scenario: 读分数
- **WHEN** 玩家在目标 `a` 上是 5 分，执行 `compute entity @s integer {type:"minecraft:score",target:"this",score:"a"}`
- **THEN** 返回 5

### Requirement: 数值提供器

SHALL 能从启用的数据包读 `context_float_provider` 和 `context_int_provider`，26.3 的各种类型都能解析，算法和原版一致：整数运算溢出、除以 0 是算不出来，浮点结果不是有限数是算不出来。原版自带的 SHALL 从官方 jar 读。写坏的、引用自己的 SHALL 不载入并写日志，不影响别的。

#### Scenario: 整数溢出
- **WHEN** 算 2147483647 加 1
- **THEN** 算不出来

#### Scenario: 向下取整的除和余
- **WHEN** 算 −7 除以 2 的 `floor_div`、`floor_mod` 和普通的除、余
- **THEN** 依次是 −4、1、−3、−1

#### Scenario: 随机的范围
- **WHEN** 0 到 3 的均匀整数算 1000 次
- **THEN** 只出现 0、1、2、3，四个都出现过

#### Scenario: 引用自己
- **WHEN** 数据包里 `t:a` 引用 `t:b`、`t:b` 引用 `t:a`，还有一个好的 `t:c`
- **THEN** 前两个没有载入，`t:c` 能用

#### Scenario: 原版自带的
- **WHEN** 从本机的官方 jar 读
- **THEN** 4 个浮点、26 个整数提供器都载入了

### Requirement: 数据包的启用和停用

世界 SHALL 记着启用的数据包（有次序，后面的盖掉前面的）和停用的数据包，随存档保存。找得到的包有 `vanilla`、`mod_data`（全部模组的数据）、世界 `datapacks` 目录里的 `file/<文件名>`。打开世界和 `/reload` 时，两个名单里都没有的新包 SHALL 自动启用、排在最上面；文件已经不在的 SHALL 从启用的里去掉。停用的包里的函数、标签、数值提供器和结构 SHALL NOT 读。没有名单的旧存档 SHALL 当作全部启用。

#### Scenario: 停用后函数没了
- **WHEN** 世界有包 `a`，里面有函数 `a:f`；执行 `datapack disable "file/a"`
- **THEN** `function a:f` 报没有这个函数

#### Scenario: 名单随存档
- **WHEN** 停用 `file/a` 后保存，再打开
- **THEN** `file/a` 还是停用的

#### Scenario: 新放进来的包
- **WHEN** 世界开着时往 `datapacks` 放一个新包，执行 `reload`
- **THEN** 它启用了，里面的函数能用

#### Scenario: 停用的包重读时不会自己启用
- **WHEN** 停用 `file/a`，执行 `reload`
- **THEN** 它还是停用的

#### Scenario: 停用的包里的结构
- **WHEN** 停用一个带结构的包，保存，重新打开世界
- **THEN** 新生成的地形里没有那种结构

### Requirement: datapack 命令

照 `DataPackCommand`，要 2 级，`create` 要 4 级。`enable` SHALL 能写 `first`、`last`、`before <包>`、`after <包>`；`list` 能写 `available`、`enabled`。报错：没有这个包 `commands.datapack.unknown`，已经启用 `commands.datapack.enable.failed`，要的特性没开 `commands.datapack.enable.failed.no_flags`，没有启用 `commands.datapack.disable.failed`。`enable`、`disable` 的返回值是改完后启用的包数。`create` SHALL 在 `datapacks` 里建一个空的包，不自动启用；已经有这个名字时报 `commands.datapack.create.already_exists`，不改原来的。

#### Scenario: 列出来
- **WHEN** 世界有启用的 `file/a` 和停用的 `file/b`，执行 `datapack list`
- **THEN** 有 `commands.datapack.list.available.success` 和 `commands.datapack.list.enabled.success` 两行，前者列着 `file/b`，后者列着 `vanilla`、`mod_data`、`file/a`

#### Scenario: 指定次序
- **WHEN** 停用的 `file/b` 用 `datapack enable "file/b" before "file/a"` 启用
- **THEN** 启用的次序里 `file/b` 在 `file/a` 前面；两个包有同名的函数时用的是 `file/a` 的

#### Scenario: 已经启用
- **WHEN** 对启用的包执行 `datapack enable`
- **THEN** 报 `commands.datapack.enable.failed`

#### Scenario: 没有这个包
- **WHEN** 执行 `datapack enable "file/nosuch"`
- **THEN** 报 `commands.datapack.unknown`

#### Scenario: 要特性的内置包
- **WHEN** 执行 `datapack enable minecart_improvements`
- **THEN** 报 `commands.datapack.enable.failed.no_flags`

#### Scenario: 建一个包
- **WHEN** 执行 `datapack create mypack "我的包"`
- **THEN** `datapacks/mypack` 里有 `pack.mcmeta` 和 `data` 目录，返回 1；再执行一次报 `commands.datapack.create.already_exists`

#### Scenario: 名字不合格
- **WHEN** 执行 `datapack create "../x" "坏名字"`
- **THEN** 报 `commands.datapack.create.invalid_name`，没有建任何目录

### Requirement: 聊天栏折行

比聊天栏宽的一行 SHALL 照原版 `ComponentRenderUtils.wrapComponents` 折成几行，接着上一行的前面空一格；折完 SHALL 最多留最近的 100 行，往上翻按折完的行数算。窗口变了宽度时 SHALL 重新折。

#### Scenario: 长的一行
- **WHEN** 聊天栏一行放得下 3 个字，加进一行 `abcdefg`
- **THEN** 画出三行：`abc`、` def`、` g`

#### Scenario: 行数上限
- **WHEN** 加进 80 行，每行折成两行
- **THEN** 聊天栏里有 100 行，是最近的那些

### Requirement: 死的时候聊天框让给死亡界面

聊天框开着时死了，SHALL 照原版 26.3 关掉聊天框、打开死亡界面，重生后按键归走路用。没发出去的字不是空白时 SHALL 留作草稿：下次按聊天键打开时填回来，灰色斜体，改一下就变回普通的字，直接按退格则整句清空；按指令键打开时只填回 `/` 开头的草稿。按 Esc 关掉或发出去以后 MUST NOT 再留着草稿。规则 `immediate_respawn` 是 `true` 时不出死亡界面，聊天框照旧开着。

#### Scenario: 打字时死了
- **WHEN** 聊天框里打了 `hello`，这时死了，再重生
- **THEN** 死亡界面出来时聊天框已经关掉；重生后按前进键是走路；再按聊天键，框里是 `hello`

#### Scenario: 草稿什么时候没了
- **WHEN** 打开带着草稿的聊天框，按 Esc 关掉或者发出去，再按聊天键
- **THEN** 框里是空的

#### Scenario: 指令键只要指令草稿
- **WHEN** 草稿是 `hello`，按指令键
- **THEN** 框里是 `/`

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
