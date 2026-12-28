## MODIFIED Requirements

<!-- 用户 2026-12-27 17:38 同意改写（规划会话 17:40 转达）：单人的服务端在自己的线程上时，命令的结果约晚一帧，和原版单人一样。 -->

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
