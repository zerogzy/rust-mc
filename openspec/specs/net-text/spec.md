# net-text Specification

## Purpose

规定说给玩家看的文字从服务端到屏幕怎么走：带语言键和参数发出去，由客户端用自己的语言翻译；每段文字各有各的颜色和字形，一直保留到画出来。

## Requirements

### Requirement: 服务端不替玩家翻译
说给玩家的文字 SHALL 带语言键和参数发出去，由客户端用自己的语言翻译：命令的反馈和说的话、标题、进度公告、实体和物品的名字、记分板和血条的名字、进度提示的标题、快捷栏上方的提示。写了 `fallback` 的，客户端没有这个键时 SHALL 用它。只有控制台、日志和写进文件的字用服务端的语言。

#### Scenario: 语言不同
- **WHEN** 服务端和客户端的语言表不同，玩家执行会说话的命令：`say`、`me`、`msg`、`teammsg`、`gamemode`、`difficulty`、`effect give`、`enchant`、`kill`、`loot`、`attribute`、`random roll`、`version`、`list uuids`
- **THEN** 收到的包里没有一个服务端语言表里的字，客户端显示的是自己语言表里的

#### Scenario: 实体的名字
- **WHEN** 在一只猪旁边执行 `/kill @e[type=pig]`，再给一个玩家发 `/tellraw @s {"selector":"@e[type=cow]"}`
- **THEN** 两行里的猪和牛都是语言键 `entity.minecraft.pig`、`entity.minecraft.cow`

#### Scenario: tellraw 的语言键
- **WHEN** 发 `/tellraw @s {"translate":"a.b","fallback":"备用 %s","with":["x"]}`，客户端没有 `a.b`
- **THEN** 聊天栏显示 `备用 x`；客户端有 `a.b` 时显示它的译文

#### Scenario: 记分项的名字
- **WHEN** 记分项的显示名写成 `{"translate":"item.minecraft.stick"}`，放在侧边栏，两个客户端的语言不同
- **THEN** 两个人看到的标题各是自己语言里的木棍；存盘再读以后还是这样

#### Scenario: 旧存档的名字
- **WHEN** 读旧存档，记分项的显示名是一个字符串，或者是几段带颜色的字
- **THEN** 名字和颜色都和原来一样

### Requirement: 文字带样式
文字 SHALL 带颜色、粗体、斜体、下划线、删除线、随机字，每项可以不写，不写的跟着外面的。几段不同样式的字 SHALL 各是各的，从命令到画面都不合并。编码再解码 SHALL 不变。

#### Scenario: 几段各是各的
- **WHEN** 发 `/tellraw @s [{"text":"红","color":"red","bold":true},{"text":"蓝","color":"blue"},"尾"]`
- **THEN** 聊天栏一行里「红」是红色粗体，「蓝」是蓝色粗体，「尾」是红色粗体

#### Scenario: 参数有自己的样式
- **WHEN** 译文是 `a %s b`，外面是金色，参数是斜体的灰色字
- **THEN** `a`、`b` 是金色不斜，中间是灰色斜体

#### Scenario: 关掉外面的
- **WHEN** 外面是斜体，里面一段写 `"italic":false`
- **THEN** 里面那段不斜，后面的还是斜的

#### Scenario: 折行
- **WHEN** 一行带样式的字比聊天栏宽
- **THEN** 折到下一行的部分样式不变，格式码不占宽

#### Scenario: 报错是红的
- **WHEN** 命令失败，反馈的参数里有带颜色的名字
- **THEN** 这一行是红的，名字是自己的颜色

#### Scenario: 队伍的颜色
- **WHEN** 玩家在红队，前缀是 `[红]`，他执行 `/say hi`
- **THEN** 名字和前缀都是红色，`hi` 不是

### Requirement: 快捷栏上方的提示发给联机的玩家
权威一侧要显示在快捷栏上方的提示，连着网络的玩家 SHALL 用 `overlay` 的系统消息收到，只发给该看到的那个人。

#### Scenario: 床用不了
- **WHEN** 白天，专用服务器上的玩家右键一张床
- **THEN** 他收到 `overlay` 的 `block.minecraft.bed.no_sleep`，第一次点时聊天栏里还有 `block.minecraft.set_spawn`，别人都收不到

#### Scenario: 模组的提示
- **WHEN** 联机的玩家执行模组指令，它要显示一行快捷栏上方的字
- **THEN** 他的快捷栏上方出现这行字，用的是他自己的语言
