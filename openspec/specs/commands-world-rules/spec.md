# commands-world-rules Specification

## Purpose

游戏规则、难度、默认游戏模式、刻速，以及管它们和出生点的命令（`gamerule`、`difficulty`、`defaultgamemode`、`seed`、`tick`、`setworldspawn`、`spawnpoint`），和改动世界的 `worldborder`、`forceload`、`clone`、`spreadplayers`：规则表、取值、权限、反馈、返回值和起作用的地方都和原版 26.3 一样，并随存档保存。

## Requirements

### Requirement: 游戏规则表

世界 SHALL 有一张游戏规则表，内容是原版 26.3 默认特性下注册的全部规则：名字、类型（布尔或整数）、默认值、整数的取值范围都和原版一致，数据从原版源码导出。新世界的每条规则 SHALL 是默认值。规则的值 SHALL 随存档保存和读回；存档里没有规则这一项时 SHALL 全部是默认值；存档里不认识的名字、类型不对或超出范围的值 SHALL 被忽略并写一条警告，那条规则用默认值。

#### Scenario: 规则表和原版导出的清单一致
- **WHEN** 把引擎的规则表和从原版 26.3 源码导出的清单逐条比
- **THEN** 条数相同，每条的名字、类型、默认值、最小值、最大值都相同，并且没有 `max_minecart_speed`

#### Scenario: 新世界是默认值
- **WHEN** 新建一个世界，查 `keep_inventory`、`random_tick_speed`、`players_sleeping_percentage`
- **THEN** 依次是 `false`、`3`、`100`

#### Scenario: 存档再读回
- **WHEN** 把 `keep_inventory` 设成 `true`、`random_tick_speed` 设成 `7`，存档，再读回
- **THEN** 这两条是 `true` 和 `7`，其余规则是默认值

#### Scenario: 旧存档没有规则
- **WHEN** 读一个没有规则这一项的存档
- **THEN** 世界能打开，全部规则是默认值，难度是普通

#### Scenario: 存档里的坏值
- **WHEN** 存档的规则里有不认识的名字、`random_tick_speed` 写成 `-5`、`keep_inventory` 写成 `3`
- **THEN** 世界能打开，这两条规则是默认值，日志里有警告

### Requirement: gamerule 命令

`/gamerule` SHALL 照原版 26.3 `GameRuleCommand`：权限 2 级；每条规则有不带命名空间和带 `minecraft:` 的两种写法；只写规则名时反馈 `commands.gamerule.query`（规则名、值），返回值布尔规则是 0 或 1、整数规则是它的值；带值时把规则改成这个值，反馈 `commands.gamerule.set`，返回值同上；新值和原来相同时 SHALL 报错 `commands.gamerule.not_set`，规则不变。值的写法 SHALL 按规则的类型和范围检查：布尔只认 `true`、`false`，整数超出范围时照原版的整数参数报错。

#### Scenario: 查一条规则
- **WHEN** 执行 `gamerule random_tick_speed`
- **THEN** 反馈 `commands.gamerule.query`，参数是 `random_tick_speed` 和 `3`，返回 3

#### Scenario: 改一条布尔规则
- **WHEN** 执行 `gamerule keep_inventory true`
- **THEN** 反馈 `commands.gamerule.set`，参数是 `keep_inventory` 和 `true`，返回 1，之后查到的是 `true`

#### Scenario: 带命名空间的写法
- **WHEN** 执行 `gamerule minecraft:random_tick_speed 10`
- **THEN** 返回 10，之后 `gamerule random_tick_speed` 返回 10

#### Scenario: 和原来相同
- **WHEN** `keep_inventory` 是 `false` 时执行 `gamerule keep_inventory false`
- **THEN** 报错 `commands.gamerule.not_set`

#### Scenario: 值超出范围或类型不对
- **WHEN** 执行 `gamerule random_tick_speed -1`、`gamerule max_snow_accumulation_height 9`、`gamerule keep_inventory 1`
- **THEN** 三条都报错，规则的值不变

#### Scenario: 没有这条规则
- **WHEN** 执行 `gamerule no_such_rule true`、`gamerule max_minecart_speed 8`
- **THEN** 两条都报语法错误

#### Scenario: 权限不够
- **WHEN** 0 级权限的玩家执行 `gamerule keep_inventory true`
- **THEN** 报错 `command.unknown.command`，规则不变

### Requirement: 关于伤害和玩家的规则起作用

下面的规则 SHALL 照原版 26.3 起作用：`drowning_damage`、`fall_damage`、`fire_damage`、`freeze_damage` 是 `false` 时玩家不受溺水、摔落、火（着火、站在火里、岩浆、营火、烫脚）、冻伤的伤害；`natural_health_regeneration` 是 `false` 时吃饱了不回血；`keep_inventory` 是 `true` 时死亡不掉物品栏、重生后物品栏还在；`immediate_respawn` 是 `true` 时死后不出死亡界面直接重生；`show_death_messages` 是 `true` 时玩家死亡的消息出现在聊天栏，`false` 时不出现；`respawn_radius` 决定在世界出生点周围多大范围里找落脚处；`players_sleeping_percentage` 大于 100 时躺在床上不跳夜。

#### Scenario: 关掉摔落伤害
- **WHEN** `fall_damage` 是 `false`，生存模式的玩家从 20 格高摔到地上
- **THEN** 血量不变

#### Scenario: 关掉溺水伤害
- **WHEN** `drowning_damage` 是 `false`，玩家的氧气耗尽以后又过了 100 刻
- **THEN** 血量不变

#### Scenario: 关掉火的伤害
- **WHEN** `fire_damage` 是 `false`，生存模式的玩家站在岩浆里 40 刻
- **THEN** 血量不变

#### Scenario: 关掉冻伤
- **WHEN** `freeze_damage` 是 `false`，玩家在细雪里冻满以后又过了 100 刻
- **THEN** 血量不变

#### Scenario: 默认值下四种伤害照旧
- **WHEN** 规则都是默认值，重复上面四个场景
- **THEN** 每个场景里玩家都掉了血

#### Scenario: 关掉自然回血
- **WHEN** `natural_health_regeneration` 是 `false`，玩家饥饿值 20、饱和大于 0、血量 10，过 200 刻
- **THEN** 血量还是 10

#### Scenario: 死亡不掉落
- **WHEN** `keep_inventory` 是 `true`，物品栏里有东西的玩家死了，再重生
- **THEN** 地上没有他的掉落物，重生后物品栏里的东西和死前一样

#### Scenario: 默认死亡掉落
- **WHEN** `keep_inventory` 是 `false`，物品栏里有东西的玩家死了，再重生
- **THEN** 东西掉在地上，重生后物品栏是空的

#### Scenario: 立即重生
- **WHEN** `immediate_respawn` 是 `true`，玩家死了
- **THEN** 不出现死亡界面，玩家在重生点活过来

#### Scenario: 死亡消息进聊天栏
- **WHEN** `show_death_messages` 是 `true`，玩家摔死
- **THEN** 聊天栏多一行死亡消息；规则是 `false` 时不多

#### Scenario: 出生点半径
- **WHEN** `respawn_radius` 是 `0`，没有重生点的玩家重生
- **THEN** 落脚处就在世界出生点那一格；规则是 `10` 时落脚处离世界出生点水平不超过 10 格

#### Scenario: 睡觉的比例凑不够
- **WHEN** `players_sleeping_percentage` 是 `101`，夜里玩家躺在床上 200 刻
- **THEN** 时间没有跳到早上，也没有比平时走得快

### Requirement: 关于世界更新的规则起作用

下面的规则 SHALL 照原版 26.3 起作用：`advance_time` 是 `false` 时一天里的时刻不走（游戏刻照走）；`advance_weather` 是 `false` 时天气的计时不走、不自己变；`random_tick_speed` 是每个区段每刻随机刻的方块数，0 时庄稼不长；`water_source_conversion`、`lava_source_conversion` 决定两个源之间会不会生成新的源；`fire_spread_radius_around_player` 是 0 时火不蔓延、−1 时不限、其余只在离玩家这么多格以内蔓延；`spread_vines` 是 `false` 时藤蔓不蔓延；`max_snow_accumulation_height` 是 0 时下雪不积雪，大于 1 时雪能积到这么多层。

#### Scenario: 时间不走
- **WHEN** `advance_time` 是 `false`，过 100 刻
- **THEN** 一天里的时刻没变，游戏刻多了 100

#### Scenario: 天气不变
- **WHEN** `advance_weather` 是 `false`，晴天还剩 10 刻就该下雨，过 100 刻
- **THEN** 还是晴天，剩下的刻数没变

#### Scenario: 随机刻的速度
- **WHEN** `random_tick_speed` 是 `0`，一块刚种下的小麦过 20000 刻
- **THEN** 小麦没有长；规则是默认值时同样的时间里长了

#### Scenario: 水源不再生成
- **WHEN** `water_source_conversion` 是 `false`，一格空位的两边各有一个水源、下面是实心方块，过 100 刻
- **THEN** 空位里是流动的水，不是水源；规则是默认值时是水源

#### Scenario: 岩浆源能生成
- **WHEN** `lava_source_conversion` 是 `true`，一格空位的两边各有一个岩浆源、下面是实心方块，过 200 刻
- **THEN** 空位里是岩浆源；规则是默认的 `false` 时不是

#### Scenario: 火不蔓延
- **WHEN** `fire_spread_radius_around_player` 是 `0`，一堆木板中间有一格火，过 2000 刻
- **THEN** 没有木板被烧掉，也没有多出火；规则是默认值、玩家在 128 格以内时木板会被烧掉

#### Scenario: 藤蔓不蔓延
- **WHEN** `spread_vines` 是 `false`，一格藤蔓周围有能长的位置，过 20000 刻
- **THEN** 藤蔓还是一格；规则是默认值时多了

#### Scenario: 不积雪
- **WHEN** `max_snow_accumulation_height` 是 `0`，寒冷的地方下雪 6000 刻
- **THEN** 地上没有雪；规则是 `3` 时有的地方雪积到 2 层以上，没有超过 3 层的

### Requirement: 关于掉落和爆炸的规则起作用

下面的规则 SHALL 照原版 26.3 起作用：`block_drops` 是 `false` 时挖方块、打掉盔甲架（`ArmorStand` 用 `Block.popResource`）不掉东西；`entity_drops` 是 `false` 时展示框和落不下的方块不掉东西；`tnt_explodes` 是 `false` 时 TNT 点不着、方块留着；`block_explosion_drop_decay`、`mob_explosion_drop_decay`、`tnt_explosion_drop_decay` 决定对应来源的爆炸炸掉的方块掉落会不会按威力减少。

#### Scenario: 挖方块不掉东西
- **WHEN** `block_drops` 是 `false`，生存模式的玩家挖掉一块石头
- **THEN** 石头没了，地上没有掉落物

#### Scenario: 实体不掉东西
- **WHEN** `entity_drops` 是 `false`，打掉一个放着物品的展示框
- **THEN** 展示框没了，地上没有掉落物

#### Scenario: TNT 点不着
- **WHEN** `tnt_explodes` 是 `false`，用打火石点一块 TNT、给另一块 TNT 通红石信号
- **THEN** 两块 TNT 都还是方块，没有点着的 TNT

#### Scenario: TNT 爆炸的掉落衰减
- **WHEN** `tnt_explosion_drop_decay` 是 `true`，一块 TNT 在一片石头中间炸开
- **THEN** 掉在地上的方块比炸掉的少；规则是默认的 `false` 时一样多

### Requirement: 关于生物的规则起作用

下面的规则 SHALL 照原版 26.3 起作用：`spawn_mobs` 是 `false` 时不自然生成生物；`spawn_monsters` 是 `false` 时不自然生成怪物分类的生物；`mob_drops` 是 `false` 时生物死了不掉东西；`mob_griefing` 是 `false` 时生物不改方块（羊不吃掉草；模组的动物也照这条，农夫琐事2 的见 `farmers-dislikes`），并且生物引起的爆炸不炸掉方块。

#### Scenario: 不生成生物
- **WHEN** `spawn_mobs` 是 `false`，玩家走进一片新的区块并过 800 刻
- **THEN** 没有自然生成的生物；规则是默认值时有

#### Scenario: 不生成怪物
- **WHEN** `spawn_monsters` 是 `false`，装着一个怪物分类的模组生物，它的生成条件都满足，过 800 刻
- **THEN** 没有生成这种生物，动物照常生成

#### Scenario: 生物不掉东西
- **WHEN** `mob_drops` 是 `false`，杀死一头牛
- **THEN** 地上没有掉落物；规则是默认值时有

#### Scenario: 羊不吃掉草
- **WHEN** `mob_griefing` 是 `false`，一只羊在草方块上待 6000 刻
- **THEN** 脚下周围的草方块没有变成泥土；规则是默认值时有变成泥土的

#### Scenario: 生物的爆炸不炸方块
- **WHEN** `mob_griefing` 是 `false`，一次来源是生物的爆炸在石头中间炸开
- **THEN** 没有方块被炸掉

### Requirement: 关于命令的规则起作用

`send_command_feedback` 是 `false` 时命令成功的反馈 SHALL 不显示给执行的玩家，失败的报错照旧显示。`max_command_sequence_length`、`max_command_forks` SHALL 是一次执行里命令条数和分叉数的上限。`max_block_modifications` SHALL 是 `fill` 一次能改的方块数上限。

#### Scenario: 不显示成功的反馈
- **WHEN** `send_command_feedback` 是 `false`，玩家执行 `time set day`，再执行一条会失败的命令
- **THEN** 第一条没有反馈，时间确实改了；第二条照旧有报错

#### Scenario: 命令条数的上限
- **WHEN** `max_command_sequence_length` 是 `10`，执行一个有 50 行 `scoreboard players add` 的函数
- **THEN** 只执行了前面一部分，分数小于 50

#### Scenario: 改方块数的上限
- **WHEN** `max_block_modifications` 是 `8`，执行一条范围是 27 格的 `fill`
- **THEN** 报错 `commands.fill.toobig`，参数是 `8` 和 `27`，没有方块被改

### Requirement: 难度

世界 SHALL 有难度：和平、简单、普通、困难，新世界和没有记难度的旧存档是普通，随存档保存。难度 SHALL 照原版 26.3 起作用：和平时饥饿值不掉，并且在 `natural_health_regeneration` 开着时每 20 刻回 1 点血、每 10 刻回 1 点饥饿值；饥饿值是 0 时，简单只掉到 10 点血，普通掉到 1 点，困难一直掉；生物打玩家和爆炸的伤害，和平是 0，简单是 `min(d/2+1, d)`，困难是 1.5 倍；蜜蜂蜇人的中毒时间简单没有、普通 10 秒、困难 18 秒；和平时怪物分类的生物不生成、已有的消失，会主动打人的生物不把玩家当目标。

#### Scenario: 难度存档
- **WHEN** 把难度改成简单，存档，再读回
- **THEN** 难度是简单

#### Scenario: 饿到掉血的下限
- **WHEN** 饥饿值是 0 的玩家血量 20，分别在简单、普通、困难下过 2000 刻
- **THEN** 血量依次停在 10、停在 1、玩家死了

#### Scenario: 和平回血回饥饿
- **WHEN** 难度是和平，玩家血量 10、饥饿值 10，过 200 刻
- **THEN** 血量是 20，饥饿值是 20

#### Scenario: 和平时关掉自然回血
- **WHEN** 难度是和平，`natural_health_regeneration` 是 `false`，玩家血量 10、饥饿值 10，过 200 刻
- **THEN** 血量是 10，饥饿值是 10

#### Scenario: 生物伤害按难度缩放
- **WHEN** 一只生物打没穿盔甲的玩家一下，原始伤害是 4，分别在和平、简单、普通、困难下
- **THEN** 玩家依次掉 0、3、4、6 点血

#### Scenario: 蜂毒的时间
- **WHEN** 蜜蜂蜇了玩家，分别在简单、普通、困难下
- **THEN** 中毒时间依次是没有、200 刻、360 刻

#### Scenario: 和平时怪物消失
- **WHEN** 世界里有一只怪物分类的模组生物和一头牛，执行 `difficulty peaceful`，过 2 刻
- **THEN** 怪物没了，牛还在

#### Scenario: 和平时不打玩家
- **WHEN** 难度是和平，夜里生存模式的玩家站在一只会主动打人的动物旁边 200 刻
- **THEN** 玩家没有被打

### Requirement: difficulty 命令

`/difficulty` SHALL 照原版 `DifficultyCommand`：权限 2 级；不带参数时反馈 `commands.difficulty.query`，返回难度的编号（0～3）；带 `peaceful`、`easy`、`normal`、`hard` 时改难度，反馈 `commands.difficulty.success`，返回 0；和现在相同时报错 `commands.difficulty.failure`。

#### Scenario: 查难度
- **WHEN** 新世界里执行 `difficulty`
- **THEN** 反馈 `commands.difficulty.query`，返回 2

#### Scenario: 改难度
- **WHEN** 执行 `difficulty hard`，再执行 `difficulty`
- **THEN** 第一条反馈 `commands.difficulty.success`、返回 0，第二条返回 3

#### Scenario: 和现在相同
- **WHEN** 难度是普通时执行 `difficulty normal`
- **THEN** 报错 `commands.difficulty.failure`

### Requirement: 默认游戏模式

世界 SHALL 有默认游戏模式，新世界里等于建世界时选的模式，随存档保存。`/defaultgamemode <模式>` SHALL 照原版 `DefaultGameModeCommands`：权限 2 级，把默认游戏模式改成它，反馈 `commands.defaultgamemode.success`（模式的名字）；单人游戏里已经在世界里的玩家模式不变，返回 0。

#### Scenario: 改默认模式
- **WHEN** 生存模式的玩家执行 `defaultgamemode creative`
- **THEN** 反馈 `commands.defaultgamemode.success`，返回 0，世界的默认模式是创造，玩家还是生存

#### Scenario: 默认模式存档
- **WHEN** 把默认模式改成旁观，存档，再读回
- **THEN** 默认模式是旁观

#### Scenario: 不认识的模式
- **WHEN** 执行 `defaultgamemode hardcore`
- **THEN** 报错，默认模式不变

### Requirement: 世界出生点的命令

`/setworldspawn [<位置>] [<朝向>]` SHALL 照原版 `SetWorldSpawnCommand`：权限 2 级；不写位置时用执行处所在的方块；位置超出能生成的范围时报错 `argument.pos.outofbounds`；成功时世界出生点和它的朝向改成给的值（不写朝向是 0、0），反馈 `commands.setworldspawn.success`（x、y、z、偏航、俯仰、维度），返回 1。之后没有重生点的玩家重生、指南针、每刻函数的执行位置 SHALL 用新的世界出生点。世界出生点的朝向 SHALL 随存档保存。

#### Scenario: 设在脚下
- **WHEN** 玩家站在 (100.5, 70, −20.5) 执行 `setworldspawn`
- **THEN** 世界出生点是 (100, 70, −21)，朝向是 0、0，反馈 `commands.setworldspawn.success`，返回 1

#### Scenario: 带位置和朝向
- **WHEN** 执行 `setworldspawn 8 65 8 90 10`
- **THEN** 世界出生点是 (8, 65, 8)，偏航 90、俯仰 10；存档再读回还是这样

#### Scenario: 重生用新的世界出生点
- **WHEN** 执行 `setworldspawn 200 64 200` 以后，没有重生点的玩家死了再重生
- **THEN** 落脚处离 (200, 200) 水平不超过 `respawn_radius` 格

#### Scenario: 位置超出范围
- **WHEN** 执行 `setworldspawn 30000000 64 0`
- **THEN** 报错 `argument.pos.outofbounds`，世界出生点不变

### Requirement: 玩家重生点的命令

`/spawnpoint [<玩家>] [<位置>] [<朝向>]` SHALL 照原版 `SetSpawnCommand`：权限 2 级；不写玩家时是执行者自己（执行者不是玩家时报错）；不写位置时用执行处所在的方块；位置超出范围时报错 `argument.pos.outofbounds`；成功时把玩家的重生点设成这个位置和朝向（偏航折到 ±180、俯仰夹到 ±90），标成强制，反馈 `commands.spawnpoint.success.single`，返回 1。强制的重生点 SHALL 照 `ServerPlayer.findRespawnAndUseSpawnBlock`：那一格是床就站到床边；不是床时，这一格和上面一格都能待人就重生在这一格、朝向用存的；否则提示 `block.minecraft.spawn.not_valid`、回世界出生点。强制和俯仰 SHALL 随存档保存。点床设的重生点照旧不是强制的。

#### Scenario: 设在空地上
- **WHEN** 执行 `spawnpoint @s 50 64 50 90 0`，然后玩家死了再重生
- **THEN** 反馈 `commands.spawnpoint.success.single`、返回 1；重生在 (50.5, 64.1, 50.5)，偏航 90

#### Scenario: 不写参数
- **WHEN** 玩家站在 (10.5, 64, 10.5) 执行 `spawnpoint`
- **THEN** 重生点是 (10, 64, 10)，是强制的

#### Scenario: 那一格被堵住
- **WHEN** 强制的重生点那一格后来被石头填上，玩家死了再重生
- **THEN** 提示 `block.minecraft.spawn.not_valid`，玩家重生在世界出生点周围，重生点被清掉

#### Scenario: 强制的重生点存档
- **WHEN** 执行 `spawnpoint @s 50 64 50 90 20`，存档，再读回，玩家死了再重生
- **THEN** 重生在 (50.5, 64.1, 50.5)，偏航 90、俯仰 20

#### Scenario: 位置超出范围
- **WHEN** 执行 `spawnpoint @s 0 64 30000000`
- **THEN** 报错 `argument.pos.outofbounds`，重生点不变

#### Scenario: 执行者不是玩家
- **WHEN** 每刻函数里执行不带参数的 `spawnpoint`
- **THEN** 这条命令失败，重生点不变

### Requirement: seed 命令

`/seed` SHALL 照原版 `SeedCommand`：单人游戏里权限 0 级；反馈 `commands.seed.success`，参数是世界种子的十进制写法（64 位有符号）；返回值是种子截成 32 位有符号整数。

#### Scenario: 小种子
- **WHEN** 种子是 12345 的世界里执行 `seed`
- **THEN** 反馈 `commands.seed.success`，参数是 `12345`，返回 12345

#### Scenario: 大种子和负种子
- **WHEN** 种子是 −4172144997902289642 的世界里执行 `seed`
- **THEN** 反馈的参数是 `-4172144997902289642`，返回值是它的低 32 位当成有符号整数

#### Scenario: 0 级权限也能用
- **WHEN** 不允许作弊的世界里玩家执行 `seed`
- **THEN** 命令成功

### Requirement: 刻速

世界 SHALL 有刻速状态，照原版 26.3 `TickRateManager`、`ServerTickRateManager`：每秒几刻（默认 20，最小 1）、是否冻结、冻结时还要走几刻、冲刺。冻结且不在走刻时，生物、方块的计划刻和随机刻、掉落物、时间、天气 SHALL 不动，玩家照常能动，每刻函数照跑。一刻的长度 SHALL 是 `max(50 ms, 1000/刻速 ms)`；刻速高于 20 或在冲刺时，世界的部分 SHALL 补跑到相应的速度，玩家仍是每秒 20 刻。冲刺 SHALL 在走完给的刻数后结束，恢复冲刺前的冻结状态，并给一条 `commands.tick.sprint.report`。刻速状态不存档。

#### Scenario: 冻结时世界不动
- **WHEN** 冻结以后过 100 刻的时间，其间玩家往前走
- **THEN** 游戏刻和一天里的时刻没变，生物没动，排着的计划刻没执行，玩家的位置变了

#### Scenario: 冻结时走几刻
- **WHEN** 冻结以后要求走 5 刻，再过 100 刻的时间
- **THEN** 游戏刻正好多了 5

#### Scenario: 冻结时函数照跑
- **WHEN** 有一个每刻给分数加 1 的每刻函数，冻结以后过 20 刻的时间
- **THEN** 分数多了 20

#### Scenario: 刻速低于 20
- **WHEN** 刻速是 10，过 2 秒
- **THEN** 游戏刻多了 20 左右（18～22），玩家的刻数也是这么多

#### Scenario: 刻速高于 20
- **WHEN** 刻速是 100，过 1 秒
- **THEN** 游戏刻多了 100 左右（90～110），玩家的刻数是 20 左右

#### Scenario: 冲刺
- **WHEN** 冻结着的世界冲刺 200 刻，等它结束
- **THEN** 游戏刻正好多了 201（原版收到命令的那一刻世界已经解冻、照走，但不算在冲刺里），结束后世界还是冻结的，聊天栏有一条 `commands.tick.sprint.report`

#### Scenario: 刻速不存档
- **WHEN** 把刻速改成 40 并冻结，存档，再读回
- **THEN** 刻速是 20，没有冻结

### Requirement: tick 命令

`/tick` SHALL 照原版 `TickCommand`，权限 3 级，子命令的语法、反馈和报错的语言键、返回值都照原版：`query` 查状态、刻速和耗时的百分位，返回刻速取整；`rate <1～10000>` 改刻速；`freeze` 冻结（先停掉冲刺和走刻），`unfreeze` 解冻；`step [<时间>]` 只在冻结时能用，`step stop` 停止走刻；`sprint <时间>` 开始冲刺，`sprint stop` 停止冲刺。各子命令的语言键和返回值见场景。

#### Scenario: 改刻速
- **WHEN** 执行 `tick rate 40`
- **THEN** 反馈 `commands.tick.rate.success`，参数是 `40.0`，返回 40，刻速是 40

#### Scenario: 刻速超出范围
- **WHEN** 执行 `tick rate 0.5`、`tick rate 10001`
- **THEN** 两条都报错，刻速不变

#### Scenario: 冻结和解冻
- **WHEN** 执行 `tick freeze`，再执行 `tick unfreeze`
- **THEN** 第一条反馈 `commands.tick.status.frozen`、返回 1，世界冻结；第二条反馈 `commands.tick.status.running`、返回 0，世界不再冻结

#### Scenario: 没冻结时走刻
- **WHEN** 没冻结时执行 `tick step 5`
- **THEN** 报错 `commands.tick.step.fail`

#### Scenario: 冻结时走刻和停止走刻
- **WHEN** 冻结时执行 `tick step 3s`，马上执行 `tick step stop`，再执行一次 `tick step stop`
- **THEN** 第一条反馈 `commands.tick.step.success`、参数是 `60`、返回 1；第二条反馈 `commands.tick.step.stop.success`；第三条报错 `commands.tick.step.stop.fail`

#### Scenario: 冲刺和停止冲刺
- **WHEN** 执行 `tick sprint 1d`，再执行 `tick sprint stop`，再执行一次 `tick sprint stop`
- **THEN** 第一条反馈 `commands.tick.status.sprinting`、返回 1；第二条反馈 `commands.tick.sprint.stop.success`，并有一条 `commands.tick.sprint.report`；第三条报错 `commands.tick.sprint.stop.fail`

#### Scenario: 打断上一次冲刺
- **WHEN** 冲刺当中再执行 `tick sprint 100`
- **THEN** 先反馈 `commands.tick.sprint.stop.success`，再反馈 `commands.tick.status.sprinting`

#### Scenario: 冻结时停掉冲刺
- **WHEN** 冲刺当中执行 `tick freeze`
- **THEN** 冲刺结束，世界冻结

#### Scenario: 查询
- **WHEN** 分别在正常、冻结、冲刺时执行 `tick query`
- **THEN** 第一行反馈依次是 `commands.tick.status.running`、`commands.tick.status.frozen`、`commands.tick.status.sprinting`，每次都有 `commands.tick.query.percentiles`，返回刻速取整

#### Scenario: 权限不够
- **WHEN** 2 级权限执行 `tick freeze`
- **THEN** 报错 `command.unknown.command`，世界没有冻结

### Requirement: 复制一片方块
`/clone [from <维度>] <起> <止> [to <维度>] <目标> [strict]` SHALL 把两角之间的方块连同方块实体、等着的计划刻复制到目标，需要 2 级权限。后面 SHALL 能接 `replace`（默认，全部）、`masked`（不要空气）、`filtered <方块谓词>`，再接 `normal`（默认）、`force`、`move`。SHALL 返回复制了几格，反馈 `commands.clone.success`。目标处原来的容器 SHALL 不撒东西。`strict` 时 SHALL 不改形状、不通知邻居。

#### Scenario: 普通复制
- **WHEN** 一块石头旁边是装着 3 个泥土的箱子，`/clone` 这两格到 5 格外
- **THEN** 目标是石头和装着 3 个泥土的箱子，源头没变，返回 2

#### Scenario: 不要空气
- **WHEN** 源头是一格石头一格空气，目标两格都是泥土，用 `masked`
- **THEN** 目标是石头和泥土，返回 1

#### Scenario: 只要一种方块
- **WHEN** 源头是石头和泥土，用 `filtered minecraft:dirt`
- **THEN** 只复制了泥土，返回 1

#### Scenario: 移动
- **WHEN** 源头是装着东西的箱子，用 `replace move`
- **THEN** 目标是装着同样东西的箱子，源头是空气，没有掉落物

#### Scenario: 目标原来是箱子
- **WHEN** 目标处是装着东西的箱子，把石头复制过去
- **THEN** 目标是石头，没有掉落物

#### Scenario: 重叠
- **WHEN** 目标和源头重叠
- **THEN** 报 `commands.clone.overlap`；用 `force` 时照样复制，结果是源头原来的样子

#### Scenario: 严格
- **WHEN** 把靠在方块上的火把单独 `strict` 复制到悬空处
- **THEN** 火把留在那里；不加 `strict` 时也按放下时的状态留着，直到邻居变化

#### Scenario: 计划刻跟着走
- **WHEN** 源头的按钮按下去还没弹起，复制它
- **THEN** 目标的按钮到时候也弹起

#### Scenario: 失败
- **WHEN** 方块数超过 `max_block_modifications`，或者有一角没加载，或者谓词一格也没选中
- **THEN** 分别报 `commands.clone.toobig`、`argument.pos.unloaded`、`commands.clone.failed`，世界没变

### Requirement: 强制加载的命令
`/forceload add|remove <起> [止]` SHALL 按方块坐标算出区块，标上或去掉强制加载；`remove all` SHALL 全部去掉；`query [位置]` SHALL 列出或查一个。需要 2 级权限。返回值和反馈 SHALL 照 `ForceLoadCommand`：增删返回改了几个，`query` 返回个数，查一个返回 1，`remove all` 返回 0。

#### Scenario: 加一个
- **WHEN** `/forceload add 20 -5`
- **THEN** 区块 `[1, -1]` 强制加载，返回 1，反馈 `commands.forceload.added.single`；再加一次报 `commands.forceload.added.failure`

#### Scenario: 加一片
- **WHEN** `/forceload add 0 0 31 31`
- **THEN** 4 个区块，返回 4，反馈 `commands.forceload.added.multiple`

#### Scenario: 去掉
- **WHEN** 有 4 个强制加载的区块，去掉其中 1 个，再 `remove all`
- **THEN** 分别反馈 `commands.forceload.removed.single`、`commands.forceload.removed.all`，最后一个也没有；再去掉报 `commands.forceload.removed.failure`

#### Scenario: 查询
- **WHEN** 一个也没有时 `query`；有两个时 `query`；查没有强制加载的位置
- **THEN** 分别是失败的反馈 `commands.forceload.added.none`、返回 2 的 `commands.forceload.list.multiple`、报 `commands.forceload.query.failure`

#### Scenario: 太多或出界
- **WHEN** 一次加 257 个区块；坐标到 30000000
- **THEN** 分别报 `commands.forceload.toobig`、`argument.pos.outofworld`

### Requirement: 强制加载的区块
强制加载的区块 SHALL 离玩家多远都加载着、不卸载；里面的计划刻、随机刻、方块实体、生物 SHALL 照常走；SHALL 随存档，再打开世界时照样加载。去掉以后 SHALL 和普通区块一样。

#### Scenario: 远处照样走
- **WHEN** 离玩家 40 个区块的地方强制加载，里面有一只羊和要长的小麦
- **THEN** 羊会动，小麦会长；去掉强制加载以后都停

#### Scenario: 随存档
- **WHEN** 加两个区块，存档，再打开
- **THEN** `/forceload query` 还是这两个

### Requirement: 散开
`/spreadplayers <中心> <间隔> <范围> [under <最高>] <按队伍> <目标>` SHALL 照 `SpreadPlayersCommand` 把目标传送到中心周围范围内的地面上，两两隔开至少"间隔"，落脚的方块要在 `entities_can_teleport_to` 里、不是液体。按队伍时同队的玩家 SHALL 到同一处，不是玩家的都算没有队伍。SHALL 返回分成几处。需要 2 级权限。

#### Scenario: 散开几只生物
- **WHEN** 3 只羊，`/spreadplayers 0 0 5 20 false @e[type=sheep]`
- **THEN** 都在 x、z 各 ±20 以内的地面上，两两相距不小于 5 减去取整的误差，返回 3，反馈 `commands.spreadplayers.success.entities`

#### Scenario: 限制高度
- **WHEN** 地面 y = 64 上面 y = 80 有一层石头，加 `under 70`
- **THEN** 落在 64 那一层

#### Scenario: 按队伍
- **WHEN** 目标是玩家和两只羊，按队伍
- **THEN** 两只羊在同一处，玩家没有队伍时也在那里，返回 1，反馈 `commands.spreadplayers.success.teams`

#### Scenario: 散不开
- **WHEN** 间隔比范围放得下的大；或者范围里只有水
- **THEN** 报 `commands.spreadplayers.failed.entities`，按队伍时是 `commands.spreadplayers.failed.teams`，谁也没动

#### Scenario: 高度太低
- **WHEN** `under` 比世界最低还低
- **THEN** 报 `commands.spreadplayers.failed.invalid.height`

### Requirement: 改世界边界的命令
`/worldborder` SHALL 有 `add`、`set <距离> [时间]`、`center <位置>`、`damage amount|buffer`、`warning distance|time`、`get`，需要 2 级权限，检查的先后、返回值和反馈照 `WorldBorderCommand`。带时间的 `add` SHALL 把时间接在还没走完的渐变后面。

#### Scenario: 马上改大小
- **WHEN** `/worldborder set 100`
- **THEN** 边界是 100 格宽，反馈 `commands.worldborder.set.immediate`，返回新旧之差取整；`get` 返回 100

#### Scenario: 慢慢改
- **WHEN** 边界 100，`/worldborder set 50 10s`
- **THEN** 反馈 `commands.worldborder.set.shrink`；100 刻以后是 75，200 刻以后是 50

#### Scenario: 接着加
- **WHEN** 边界 100，`add 10 10s`，过 100 刻再 `add 10 10s`
- **THEN** 从 105 变到 115，用 300 刻

#### Scenario: 中心
- **WHEN** `/worldborder center 10 20`
- **THEN** 中心在那里，返回 0；再来一次报 `commands.worldborder.center.failed`；超过 29999984 报 `commands.worldborder.set.failed.far`

#### Scenario: 伤害和警告
- **WHEN** 依次改 `damage amount 1`、`damage buffer 2`、`warning distance 10`、`warning time 20s`
- **THEN** 都改了，返回 1、2、10、400；各再来一次都报没有变化

#### Scenario: 大小不对
- **WHEN** 设成现在的大小、0.5、负数
- **THEN** 分别报 `commands.worldborder.set.failed.nochange`、`commands.worldborder.set.failed.small`、`commands.worldborder.set.failed.small`

### Requirement: 联机时的刻速

专用服务器 SHALL 照「刻速」一条走：低于 20 时一刻变长，高于 20 或在冲刺时补跑世界，玩家仍是每秒 20 刻；冲刺结束时 `commands.tick.sprint.report` 写进日志，并照 `broadcast-console-to-ops` 和规则 `send_command_feedback` 告诉在线的管理员。服务器 SHALL 把刻速、冻结没有、还要走几刻告诉每个客户端，刚进来的也发；客户端 SHALL 照刻速放慢自己的一刻（不比 50 ms 短），冻结时世界的刻数停住，玩家照常能动。

#### Scenario: 服务器上刻速高于 20
- **WHEN** 专用服务器上执行 `tick rate 100`，走 20 刻
- **THEN** 世界多了 100 刻左右（90～110），玩家的刻数多了 20

#### Scenario: 服务器上冲刺
- **WHEN** 专用服务器冻结以后执行 `tick sprint 200`，等它结束
- **THEN** 世界多了 201 刻，仍是冻结的，日志里有一条 `commands.tick.sprint.report`，在线的管理员也收到，不是管理员的收不到

#### Scenario: 客户端跟着慢下来
- **WHEN** 服务器上执行 `tick rate 10`，联机的客户端过 1 秒
- **THEN** 客户端走了 10 刻左右（9～11）

#### Scenario: 冻结和走几刻
- **WHEN** 服务器冻结以后过一阵，再执行 `tick step 5`
- **THEN** 客户端手里的世界刻数先停住，再正好多 5，和服务器相同；其间玩家能走动

#### Scenario: 冻结以后才进来
- **WHEN** 服务器已经冻结、刻速是 10，这时进来一个人
- **THEN** 他的客户端知道冻结了、刻速是 10，世界刻数和服务器相同
