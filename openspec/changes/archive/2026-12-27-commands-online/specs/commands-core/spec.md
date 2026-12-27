## ADDED Requirements

### Requirement: 命令够得着每个在线的玩家

几个玩家在场时，每人 SHALL 是一个单独的实体：玩家名（不分大小写）、UUID 和选择器选得到每个人，条件和次序照 `EntitySelector`，看的都是那个人自己的位置、朝向、等级、模式、标签、分数、队伍、NBT、进度。`@a` 的次序 SHALL 是进来的先后。没有人在场时 SHALL 一个玩家也选不到。

#### Scenario: 按名字找别人

- **WHEN** 甲、乙在场，甲执行 `tp 乙 10 64 10`（乙的名字大小写不同也行）
- **THEN** 乙到了 (10.5, 64, 10.5)，甲没动

#### Scenario: 按远近选

- **WHEN** 甲在原点，乙在 3 格外，丙在 9 格外，甲依次选 `@a[distance=..5]`、`@a[sort=furthest,limit=1]`、`@a[sort=nearest,limit=2]`、`@p[distance=1..]`
- **THEN** 分别是甲和乙、丙、甲和乙、乙

#### Scenario: 按每人自己的样子选

- **WHEN** 甲生存、乙创造；乙 7 级、有标签 `x`、手里拿着石头、完成了一个进度，甲都没有；甲依次用 `gamemode=creative`、`level=7`、`tag=x`、`nbt={SelectedItem:{id:"minecraft:stone"}}`、`advancements={…=true}` 选 `@a`
- **THEN** 每次都只选到乙；条件取反的（`gamemode=!creative`、`tag=!x`）只选到甲

#### Scenario: 没有人在场

- **WHEN** 服务器上没有人，控制台执行 `execute if entity @a`
- **THEN** 不成立

### Requirement: 对几个玩家做的命令逐人执行

选到几个玩家时，命令 SHALL 对每个人各做一遍，只动那个人的东西。反馈照原版：一个人时写名字，几个人时写人数（`….multiple`）；返回值照原版那条命令。`title`、`tellraw`、`msg` 的话 SHALL 只有选到的人收到，反馈 SHALL 只有发命令的人收到。`tellraw`、`title` 的文字给每个人各算一遍，分数的名字写 `*` 时 SHALL 是收的那个人。

#### Scenario: 给每个人东西

- **WHEN** 甲执行 `give @a stone 3`，甲、乙在场
- **THEN** 两人各多 3 块石头，返回 2，反馈是 `commands.give.success.multiple`

#### Scenario: 只改别人的

- **WHEN** 甲执行 `gamemode creative 乙`
- **THEN** 乙是创造模式，乙的聊天栏有 `gameMode.changed`；甲还是生存模式，收到 `commands.gamemode.success.other`

#### Scenario: 经验

- **WHEN** 甲执行 `experience add @a 5 levels`、`experience query 乙 levels`
- **THEN** 两人各多 5 级，前一条返回 2，后一条返回乙的等级

#### Scenario: 私聊

- **WHEN** 甲执行 `msg 乙 你好`
- **THEN** 甲的聊天栏有 `commands.message.display.outgoing`，乙的有 `commands.message.display.incoming`，丙什么也没收到

### Requirement: 换成别的玩家执行

`execute as <玩家>` 之后，执行者 SHALL 是那个人：`@s`、不写目标的命令、用到执行者物品和进度的都是他的。命令的反馈和报错 SHALL 仍然给发命令的人（`CommandSourceStack.withEntity` 不换 `source`）；直接说给执行者的话（`sendSystemMessage`、`sendChatMessage`：`msg` 的“你对某某说”、`version`）SHALL 给换成的那个人。

#### Scenario: 每人对自己做

- **WHEN** 甲、乙在场，站在不同地方，甲执行 `execute as @a at @s run tp @s ~ ~1 ~`
- **THEN** 两人各从自己的地方升高 1 格

#### Scenario: 反馈给谁

- **WHEN** 甲执行 `execute as 乙 run clear`，乙身上有石头
- **THEN** 乙的石头没了，甲的物品没变；反馈只有甲收到

#### Scenario: 替别人私聊

- **WHEN** 甲执行 `execute as 乙 run msg 丙 你好`
- **THEN** `commands.message.display.outgoing` 是乙收到，丙收到 `commands.message.display.incoming`、写的是乙说的，甲什么也没收到

### Requirement: 标签和进度跟着玩家

玩家的标签、学会的配方、进度 SHALL 属于他自己：离开时带走，再进来还在，不落到用了同一个编号的别人身上。专用服务器 SHALL 把它们存进他的玩家存档；没有这一项的旧存档照读。

#### Scenario: 离开再进来

- **WHEN** 乙有标签 `x`、完成了一个进度，离开；丁进来，用了乙的编号；乙再进来
- **THEN** 丁没有 `x`、没有那个进度，乙都有

#### Scenario: 存盘

- **WHEN** 专用服务器上乙有标签 `x`，存盘、停服、重开，乙进来
- **THEN** 乙有标签 `x`

### Requirement: data modify 的 compute 来源

照 `DataCommands`、`LootContextSources`。`data modify <目标> <路径> <操作> compute` 后面 SHALL 能接 `default`、`block <位置>`、`entity <目标>`，再接 `float <提供器>` 或 `integer <提供器>`，算出来的一个数作来源，分别写成 `float`、`int`。算不出来或者不是有限数时 SHALL 用 0，不报错。

#### Scenario: 写进存储

- **WHEN** 依次执行 `data modify storage x:y a set compute default integer +7`、`data modify storage x:y b set compute default float +1.5`（不带正号会读成名字）
- **THEN** 存储是 `{a:7,b:1.5f}`

#### Scenario: 算不出来

- **WHEN** 整数提供器除以 0，用 `compute default integer` 写进 `c`
- **THEN** `c` 是 0，命令成功

#### Scenario: 没加载的位置

- **WHEN** 用 `compute block` 指一个没加载的位置
- **THEN** 报 `argument.pos.unloaded`，存储不变
