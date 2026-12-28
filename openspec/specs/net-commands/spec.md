# net-commands Specification

## Purpose

规定聊天、命令、命令的反馈、标题、命令树和补全怎么在客户端和服务端之间走包：单人（内嵌服务端）和专用服务器同一条路，执行只在服务端，客户端只读收到的内容，不直接碰命令引擎。

## Requirements

### Requirement: 聊天栏的一行走上行包
聊天栏发出的一行 SHALL 变成上行包交给服务端：`/` 开头的是 `ServerboundChatCommand`，不带 `/`；别的是 `ServerboundChat`。单人时 SHALL 不等下一刻就办；服务端和画面在同一条线程上时，发出的那次调用返回前 SHALL 办完。

#### Scenario: 单人执行命令
- **WHEN** 服务端和画面在同一条线程上，允许作弊的单人世界里，从聊天栏发 `/time set 1000`，不走刻
- **THEN** 世界时间是 1000，客户端收到一条系统消息，翻译键是 `commands.time.set.absolute`

#### Scenario: 在自己的线程上执行命令
- **WHEN** 服务端在自己的线程上，允许作弊的单人世界里，从聊天栏发 `/time set 1000`
- **THEN** 服务端的世界时间从 1000 往后走，客户端收到同样的系统消息

#### Scenario: 单人说话
- **WHEN** 名叫 Alice 的玩家在单人世界里说 `hello`
- **THEN** 客户端收到系统消息 `chat.type.text`，参数是 `Alice` 和 `hello`

#### Scenario: 不允许的字符
- **WHEN** 单人时发出一行带 `§` 的话
- **THEN** 那个字符被去掉，其余照常显示，连接不断

#### Scenario: 服务端不收不允许的字符
- **WHEN** 客户端直接把带 `§` 或者换行的命令发给专用服务器
- **THEN** 这条命令不执行，连接断开，原因是 `multiplayer.disconnect.illegal_characters`

### Requirement: 反馈走系统消息
命令的反馈 SHALL 用 `ClientboundSystemChat` 只发给发命令的人，带翻译键，由客户端翻译；失败的 SHALL 是红色，自己有颜色的用自己的。命令说给所有人的话 SHALL 在反馈前面。

#### Scenario: 不认识的命令
- **WHEN** 发 `/nosuchcommand`
- **THEN** 客户端多两行红字，第一行是 `command.unknown.command`

#### Scenario: 说话在反馈前面
- **WHEN** 用 `/function` 执行一个里面有 `say` 的函数
- **THEN** 客户端先收到 `say` 的那一行，再收到函数执行完的反馈

#### Scenario: 带颜色的字
- **WHEN** 发 `/tellraw @s {"text":"hi","color":"gold"}`
- **THEN** 聊天栏多一行金色（`FFAA00`）的 `hi`

#### Scenario: 函数说的话
- **WHEN** 每刻跑的函数里有 `say`，走一刻
- **THEN** 这一刻走完客户端就收到那一行，只有一次

#### Scenario: 颜色能编码
- **WHEN** 带颜色的文字编码再解码，外面和参数里都有颜色
- **THEN** 得到的和原来一样；嵌套超过 16 层的解码出错

### Requirement: 标题走包
`title` 命令 SHALL 走 `ClientboundSetTitleText`、`ClientboundSetSubtitleText`、`ClientboundSetActionBarText`、`ClientboundSetTitlesAnimation`、`ClientboundClearTitles`；`overlay` 的系统消息 SHALL 显示在快捷栏上方，不进聊天栏。

#### Scenario: 标题
- **WHEN** 依次发 `/title @s times 1 2 3`、`/title @s subtitle "b"`、`/title @s title "a"`、`/title @s actionbar "c"`、`/title @s clear`、`/title @s reset`
- **THEN** 客户端依次收到时间 1、2、3，小字 `b`，大字 `a`，快捷栏上方的 `c`，清掉，清掉并且时间也变回默认

#### Scenario: 快捷栏上方的消息
- **WHEN** 客户端收到 `overlay` 为真的系统消息
- **THEN** 聊天栏不多行，快捷栏上方显示它

### Requirement: 命令树发给客户端
玩家进来时服务端 SHALL 发 `ClientboundCommands`，里面只有他的权限能用的节点；权限变了 SHALL 重发。模组指令在内，和模组指令重名的原版命令不在内。

#### Scenario: 只有能用的
- **WHEN** 不允许作弊的单人世界，玩家进来
- **THEN** 收到的树里有 `help`、`me`，没有 `time`、`give`

#### Scenario: 打开作弊
- **WHEN** 单人世界改成允许作弊
- **THEN** 重发一次命令树，里面有 `time`、`give`；没有再改就不再发

#### Scenario: 重定向
- **WHEN** 看允许作弊时发的树
- **THEN** `execute run` 重定向到根，`execute as <targets>` 重定向到 `execute`；这棵树能编码，解码后和原来一样

#### Scenario: 参数类型
- **WHEN** 看树里 `time set` 的参数
- **THEN** 类型是 `minecraft:time`，属性是 4 个字节的最小值 0

#### Scenario: 专用服务器的权限
- **WHEN** 普通玩家进专用服务器，之后控制台执行 `op` 他，再 `deop` 他
- **THEN** 他先收到没有 `ban`、`give` 的树，再收到两样都有的，再收到都没有的

### Requirement: 补全读收到的命令树
<!-- 「要问服务端的」用户 2026-12-27 23:0x 同意照 17:38 那几条同样改写（规划会话转达）：单人的服务端在自己的线程上时，候选约晚一帧。 -->
客户端 SHALL 只用收到的命令树和玩家列表补全，不问本地的命令引擎。候选要看服务端状态的 SHALL 用 `ServerboundCommandSuggestion` 去问，回答到了更新候选。单人的服务端和画面在同一条线程上时 SHALL 在同一帧里得到回答；在自己的线程上时 SHALL 收到就办，不等下一刻。

#### Scenario: 本地就知道的
- **WHEN** 允许作弊，输入 `/gamemode `、`/execute as @s run ti`
- **THEN** 候选分别有 `creative`，和只有 `time`、`title` 这些 `ti` 开头的命令；没有问服务端

#### Scenario: 在线的人
- **WHEN** Alice、Bob 都在专用服务器上，Alice 是管理员，Alice 补全 `/kick `
- **THEN** 候选里有 `Alice`、`Bob` 和 `@a`

#### Scenario: 要问服务端的
- **WHEN** 服务端和画面在同一条线程上，允许作弊，输入 `/datapack enable `
- **THEN** 客户端问一次服务端，同一帧里候选有没启用的数据包；接着打这个词的几个字不再问

#### Scenario: 在自己的线程上问服务端
- **WHEN** 服务端在自己的线程上，允许作弊，输入 `/datapack enable `
- **THEN** 客户端问一次服务端，回答到了以后候选有没启用的数据包，不再问

#### Scenario: 过时的回答
- **WHEN** 问了一次还没回答，又改成问别的，然后先收到前一个的回答
- **THEN** 前一个的回答不用，等后一个的

#### Scenario: 模组自己的候选
- **WHEN** 模组指令的参数用 `suggests` 给候选，客户端补全它
- **THEN** 候选是模组给的那些

#### Scenario: 不认识的参数类型
- **WHEN** 收到的树里有客户端不认识的参数类型，后面还有字面量
- **THEN** 这个参数当成一个词，它后面的字面量照常补全，它自己的候选去问服务端

#### Scenario: 客户端不碰命令引擎
- **WHEN** 搜客户端非测试代码里直接执行命令、直接问引擎补全的地方
- **THEN** 一处也没有

### Requirement: 单人也有玩家列表
内嵌的服务端 SHALL 在玩家进来时发玩家列表，里面有他自己。

#### Scenario: 自己在里面
- **WHEN** 名叫 Alice 的玩家进单人世界
- **THEN** 客户端的玩家列表是 `Alice` 一个人，UUID 是他的
