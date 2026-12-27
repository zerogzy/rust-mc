# mod-commands Specification

## Purpose

模组注册聊天栏指令：字面量、参数、执行函数、权限等级、补全，照 NeoForge 26.3 的 `RegisterCommandsEvent` 和 Brigadier 1.3.10。试点是 Carry On 2.12.4 的 `/carryon`。

## Requirements

### Requirement: 注册指令

照 `RegisterCommandsEvent` 和 `CommandDispatcher.register`。模组 SHALL 能在 `init` 里注册指令树：字面量节点和参数节点，每个节点可以有执行函数、权限条件和子节点。同名的节点 SHALL 合并：子节点并在一起，后注册的执行函数盖掉先前的，权限条件保留先注册的。

#### Scenario: 执行到对应的函数

- **WHEN** 测试模组注册 `/rmctest ping` 和 `/rmctest add <a> <b>`（两个整数），执行 `rmctest add 2 3`
- **THEN** 只有 `add` 的执行函数调了 1 次，读到 a 是 2、b 是 3；执行结果是它返回的数

#### Scenario: 分两次注册合并

- **WHEN** 测试模组分两次注册 `/rmctest one` 和 `/rmctest two`
- **THEN** 两条都能执行

#### Scenario: 后注册的执行函数盖掉先前的

- **WHEN** `/rmctest one` 注册两次，执行函数分别返回 1 和 2，执行 `rmctest one`
- **THEN** 结果是 2

### Requirement: 参数类型

照 Brigadier 的参数类型和原版 `EntityArgument`。SHALL 支持：布尔、整数、长整数、单精度数、双精度数（数字都可以带最小、最大值），字符串（一个词、可以加引号的、一直到行尾的），一个玩家、多个玩家。玩家可以写名字、`@s`、`@p`、`@a`、`@r`；单人游戏里都是执行者自己。

#### Scenario: 各种参数读出来的值

- **WHEN** 依次执行带布尔、长整数、双精度数、一个词、加引号的字符串、到行尾的字符串参数的指令，参数写 `true`、`5000000000`、`-1.5`、`abc`、`"a \"b\" c"`、`hello big world`
- **THEN** 执行函数依次读到 true、5000000000、-1.5、`abc`、`a "b" c`、`hello big world`

#### Scenario: 玩家选择器

- **WHEN** 依次用 `@s`、`@p`、`@a`、`@r` 和执行者的名字 `Player` 作多个玩家参数
- **THEN** 每次执行函数都读到 1 个玩家，就是执行者

#### Scenario: 没有这个玩家

- **WHEN** 多个玩家参数写 `Nobody`
- **THEN** 执行失败，错误的语言键是 `argument.entity.notfound.player`

#### Scenario: 选到了非玩家

- **WHEN** 多个玩家参数写 `@e`
- **THEN** 执行函数没有调，错误的语言键是 `argument.player.entities`

### Requirement: 解析错误

照 `CommandDispatcher.parseNodes` 和原版 `Commands.finishParsing`。指令解析不成功时 SHALL NOT 调执行函数，SHALL 给出原版的错误语言键和参数、出错的位置。

#### Scenario: 不认识的子指令

- **WHEN** 执行 `rmctest nothing`
- **THEN** 错误的语言键是 `command.unknown.argument`，位置是 8

#### Scenario: 指令没写完

- **WHEN** 执行 `rmctest`，这个节点没有执行函数
- **THEN** 错误的语言键是 `command.unknown.command`，位置是 7

#### Scenario: 不是整数

- **WHEN** 执行 `rmctest add x 3`
- **THEN** 错误的语言键是 `parsing.int.expected`，位置是 12

#### Scenario: 超出范围

- **WHEN** 整数参数的范围是 0～10，执行时写 11
- **THEN** 错误的语言键是 `argument.integer.big`，参数是 10 和 11，位置在这个参数开头

#### Scenario: 参数后面多了字

- **WHEN** 执行 `rmctest add 2 3x`
- **THEN** 错误的语言键是 `command.expected.separator`，位置是 15

### Requirement: 权限等级

照原版 `PermissionLevel` 和 `CommandNode.canUse`。指令节点 SHALL 能要求权限等级（0～4）。执行者不够格时，这个节点 SHALL 当作不存在：不能执行，不出现在补全里。单人游戏里玩家是 4 级。

#### Scenario: 等级不够

- **WHEN** `/rmctest admin` 要求 2 级，1 级的执行者执行它
- **THEN** 执行函数没有调，错误的语言键是 `command.unknown.argument`

#### Scenario: 等级够

- **WHEN** 2 级的执行者执行 `/rmctest admin`
- **THEN** 执行函数调了 1 次

### Requirement: 执行函数能做的事

执行函数 SHALL 能读执行者（玩家、手上的物品、权限等级）和世界，能交命令（和事件处理器的一样执行），能发成功和失败的反馈，能返回错误。

#### Scenario: 交命令和发反馈

- **WHEN** 执行函数读玩家主手的物品，交出"给玩家 1 个圆石"的命令，发一条成功反馈；玩家主手拿着苹果，执行这条指令
- **THEN** 执行函数读到苹果；交出的命令里有给 1 个圆石；反馈是 1 条成功的文字

#### Scenario: 返回错误

- **WHEN** 执行函数返回一条自己写的错误
- **THEN** 执行结果是失败，反馈里有这条错误

### Requirement: 补全

照 `CommandDispatcher.getCompletionSuggestions`。SHALL 按已经输入的部分给出下一个词的候选：字面量、布尔的 `true` 和 `false`、玩家参数的玩家名和选择器、参数自己给的候选；只给执行者有权限用的。

#### Scenario: 子指令的候选

- **WHEN** `/rmctest` 下面有 `ping`、`add` 和要求 2 级的 `admin`，1 级的执行者输入 `rmctest ` 后取候选
- **THEN** 候选是 `add`、`ping`

#### Scenario: 参数的候选

- **WHEN** 分别在布尔参数、玩家参数、自己给了候选 `red` 和 `blue` 的字符串参数处取候选
- **THEN** 依次是 `false`、`true`；`@a`、`@e`、`@n`、`@p`、`@r`、`@s`、`Player`；`blue`、`red`

### Requirement: Carry On 的指令

照 Carry On 2.12.4 的 `CommandCarryOn`。SHALL 有 `/carryon debug`、`/carryon clear [目标]`、`/carryon place [目标]`；`clear` 带目标和 `place` 要求 2 级。`clear` 清掉手上搬着的东西（东西消失）；`place` 把搬着的东西放在玩家旁边最近的空格（每个方向最多差 3 格，要站得住、不和玩家和生物重叠，找不到就掉成物品）；两者都去掉玩家的缓慢效果（`clear` 只在搬着东西时去）。反馈文字照 jar，数的是目标玩家的人数。`debug` 显示搬着的是什么，没搬东西时什么也不显示。

#### Scenario: 清掉

- **WHEN** 玩家搬着一个装着 3 个圆石的箱子，有缓慢效果，执行 `/carryon clear`
- **THEN** 手上没有搬着东西，没有缓慢效果，世界里没有新的箱子和掉落物，反馈是 `Cleared 1 Item!`

#### Scenario: 没搬东西也这么说

- **WHEN** 玩家没搬东西、有缓慢效果，执行 `/carryon clear`
- **THEN** 反馈是 `Cleared 1 Item!`，缓慢效果还在

#### Scenario: 放下

- **WHEN** 玩家搬着一个装着 3 个圆石的箱子，执行 `/carryon place`，世界推进 1 刻
- **THEN** 手上没有搬着东西；玩家 3 格以内有一个箱子，不和玩家重叠，里面有 3 个圆石；反馈是 `Placed 1 Item!`

#### Scenario: 没有地方放

- **WHEN** 玩家四周 3 格以内都是石头，搬着一个装着 3 个圆石的箱子，执行 `/carryon place`，世界推进 1 刻
- **THEN** 手上没有搬着东西，掉落物里有 1 个箱子和 3 个圆石

#### Scenario: 权限

- **WHEN** 1 级的执行者分别执行 `/carryon clear`、`/carryon clear @s`、`/carryon place`
- **THEN** 第一条执行，后两条报错、什么也没做

#### Scenario: 调试搬着的方块

- **WHEN** 玩家搬着一个箱子，执行 `/carryon debug`
- **THEN** 反馈有 3 行，开头依次是 `Block: `、`BlockState: `、`NBT: `，第一行含有 `minecraft:chest`

#### Scenario: 调试时没搬东西

- **WHEN** 玩家没搬东西，执行 `/carryon debug`
- **THEN** 没有反馈，结果是 0

### Requirement: 聊天栏里的模组指令

聊天栏里以 `/` 开头的一行，第一个词是模组注册的指令时 SHALL 交给它执行，反馈按行显示：成功白色，失败红色，文字自己带颜色的用那个颜色；解析错误显示两行红字：错误说明，和出错位置之前最多 10 个字加剩下的字加"此处"标记。和原版命令重名时模组的优先。`/help` SHALL 一行列一条指令，依次是原版的、模组的，只列玩家有权限的。输入框的补全 SHALL 含有模组指令。玩家死着时 SHALL 照常执行，同原版。

#### Scenario: 执行和反馈
- **WHEN** 测试模组注册 `/rmctest ping`，反馈成功文字 `pong`；玩家在聊天栏发 `/rmctest ping`
- **THEN** 聊天栏多一行白色的 `pong`

#### Scenario: 出错时的两行
- **WHEN** 玩家发 `/rmctest add x 3`
- **THEN** 聊天栏多两行红字，第一行是 `parsing.int.expected` 的文字，第二行是 `...ctest add x 3` 后面接 `command.context.here` 的文字

#### Scenario: 和原版重名
- **WHEN** 测试模组也注册了 `/time`，玩家发 `/time`
- **THEN** 调的是模组的执行函数，世界时间不变

#### Scenario: 都不认识的指令
- **WHEN** 玩家发 `/nosuchcommand`
- **THEN** 聊天栏显示 `command.unknown.command` 的文字，和没有模组指令时一样

#### Scenario: help 里有
- **WHEN** 玩家发 `/help`
- **THEN** 显示的文字里有 `/time`，后面有 `/rmctest`

#### Scenario: 输入框补全
- **WHEN** 玩家打开聊天栏输入 `/rmct`，按 Tab
- **THEN** 输入框变成 `/rmctest`；接着输入空格和 `pi` 再按 Tab，变成 `/rmctest ping`

#### Scenario: 死着时照常执行
- **WHEN** 玩家死着，发 `/rmctest ping`
- **THEN** 执行函数调了 1 次

### Requirement: 控制台执行模组指令
专用服务器的控制台 SHALL 能以 4 级执行模组注册的指令，开头的 `/` 可有可无，和原版命令重名时模组的优先。只能由玩家做的指令 SHALL 报 `permissions.requires.player`，什么也不改；不用玩家的 SHALL 照常执行，反馈显示在控制台。服务器上没有人时也 SHALL 能执行。

#### Scenario: 不用玩家的指令
- **WHEN** 装着 FTB Essentials，没有人在线，控制台执行 `kit list`
- **THEN** 没有报错，反馈的第一行是 `ftbessentials.kit.count`，参数是 0

#### Scenario: 只能由玩家做的指令
- **WHEN** 只有 Alice 在线，控制台依次执行 `heal`、`fly`、`sethome`、`spawn`、`hat`、`trashcan`、`speed 50`、`setwarp a`、`carryon clear`
- **THEN** 每次都报 `permissions.requires.player`，Alice 的位置、血量、飞行、物品和附件都不变，也没有多出路径点

#### Scenario: 控制台写错了
- **WHEN** 控制台执行 `kit nosuch`
- **THEN** 报解析错误，带着出错的位置

#### Scenario: 控制台打开末影箱
- **WHEN** Alice 在线，控制台执行 `enderchest` 和 `enderchest Alice`
- **THEN** 都是一行失败的反馈 `ftbessentials.enderchest.unable`，Alice 没有打开界面

### Requirement: 对选到的玩家做
指令写明对某个玩家参数选到的人做时，SHALL 到在线的人里找，对选到的每个人各做一次，效果都落在他身上，发命令的人自己不变（没选到自己时）；反馈 SHALL 给发命令的人，权限 SHALL 按发命令的人算。玩家参数写名字（不分大小写）、`@s`、`@p`、`@a`、`@r`；只有 `@a` 选得到死着的。一个也没选到时 SHALL 报 `argument.entity.notfound.player`，不执行。

#### Scenario: 玩家治疗别人
- **WHEN** Alice、Bob 在线都受了伤，Alice 有 2 级，执行 `heal bob`
- **THEN** Bob 的血满了，Alice 的血不变

#### Scenario: 控制台治疗玩家
- **WHEN** Alice、Bob 在线都受了伤，控制台执行 `heal Bob`
- **THEN** Bob 的血满了，Alice 的血不变

#### Scenario: 给所有人
- **WHEN** 有一个装着石头的套件 `a`，Alice、Bob 在线，控制台执行 `kit give @a a`
- **THEN** 两人的物品栏里各多一份石头，反馈有两行

#### Scenario: 控制台的选择器
- **WHEN** Alice 站在世界出生点旁边，Bob 在远处，控制台依次执行 `feed @s`、`fly @p`
- **THEN** `feed @s` 报 `argument.entity.notfound.player`，`fly @p` 只有 Alice 会飞

#### Scenario: 没有这个人
- **WHEN** Alice 执行 `heal Nobody`，控制台在没有人在线时执行 `heal @p`、`kit give @a a`
- **THEN** 都报 `argument.entity.notfound.player`

#### Scenario: 权限按发命令的人算
- **WHEN** Alice 是 0 级，Bob 是 4 级，Alice 执行 `heal Bob`
- **THEN** 报不认识的命令，Bob 的血不变
