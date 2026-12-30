# ftb-essentials Specification

## Purpose

FTB Essentials 2101.1.10 的指令，作为模组 `ftbessentials` 提供：家、路径点、返回、随机传送、治疗饱食飞行无敌速度、随身界面、套件。

## Requirements

### Requirement: 默认不装

模组 `ftbessentials` SHALL 在 `--mods` 里写上时才装。没装时引擎 SHALL 没有它的任何指令。

#### Scenario: 没装
- **WHEN** 不带 `--mods` 启动，允许作弊的世界里发 `/heal`、`/home`
- **THEN** 都报 `command.unknown.command`

#### Scenario: 装上
- **WHEN** 装了模组，允许作弊的世界里求空指令的补全
- **THEN** 有 `heal`、`home`、`kit`、`give_me_kit`、`open`，没有 `anvil`、`crafting`、`stonecutter`

### Requirement: 权限等级照 jar

谁都能用的 SHALL 是 back、playerspawn、spawn、rtp、home、sethome、delhome、listhomes、warp、listwarps、trashcan、不带参数的 enderchest 和 speed、give_me_kit。要 2 级的 SHALL 是 heal、feed、extinguish、fly、god、hat、jump、setwarp、delwarp、open、kit、带参数的 enderchest 和 speed。没有权限的 SHALL 当作没有。

#### Scenario: 不允许作弊
- **WHEN** 不允许作弊的世界里发 `/sethome`、`/heal`
- **THEN** 前一条成功，后一条报 `command.unknown.command`，血量不变

#### Scenario: 参数要权限
- **WHEN** 0 级的执行者发 `/speed`、`/speed 50`
- **THEN** 前一条反馈 `ftbessentials.speed_boost.none`，后一条报解析错误

### Requirement: 传送的冷却和落点

传送 SHALL 落在目标方块的中心、y 加 0.1，速度清零。冷却是 back 30 秒，home、warp 各 10 秒，spawn 和 playerspawn 共用 10 秒，rtp 600 秒，创造模式也 SHALL 有冷却。冷却没到时 SHALL 报 `ftbessentials.teleport.on_cooldown`（剩余时间），位置不变。冷却不随存档。

#### Scenario: 回家
- **WHEN** 在 (10.3, 70, 5.8) 发 `/sethome`，走开，发 `/home`
- **THEN** 玩家在 (10.5, 70.1, 5.5)，朝向是设家时的，速度是 0

#### Scenario: 冷却没到
- **WHEN** 创造模式下连着发两次 `/home`
- **THEN** 第二次报 `ftbessentials.teleport.on_cooldown`，返回 0，位置不变

#### Scenario: 共用冷却
- **WHEN** 发 `/spawn`，马上发 `/playerspawn`
- **THEN** 第二条报冷却

#### Scenario: 重新打开世界
- **WHEN** 发 `/home` 后存档，重新打开，再发 `/home`
- **THEN** 成功

### Requirement: 家和路径点

每人 SHALL 最多一个家，名字不写是 `home`，存成小写；已满而名字是新的时报 `ftbessentials.home.too_many`。路径点全世界共用、不限个数。没有这个名字时，传送 SHALL 报 `ftbessentials.unknown_dest`，删除 SHALL 报 `ftbessentials.home.not_found`、`ftbessentials.warp.not_found`。`listhomes`、`listwarps` 为空时 SHALL 反馈 `ftbessentials.none`，否则每个一行 `ftbessentials.home.show_home`（名字、水平距离取整加 `m`），`listhomes` 前面还有 `ftbessentials.home.for_player` 和 `---` 两行。两样都 SHALL 随存档。

#### Scenario: 第二个家
- **WHEN** 已有家 `home`，发 `/sethome 矿洞`
- **THEN** 报 `ftbessentials.home.too_many`，仍只有一个家

#### Scenario: 覆盖同名
- **WHEN** 已有家 `home`，走开后再发 `/sethome HOME`
- **THEN** 成功，家在新的位置

#### Scenario: 没有这个路径点
- **WHEN** 发 `/warp 没有`
- **THEN** 反馈 `ftbessentials.unknown_dest`，返回 0

#### Scenario: 列出来
- **WHEN** 设了路径点 `a`，往东走 30 格，发 `/listwarps`
- **THEN** 有一行，参数是 `a` 和 `30m`

#### Scenario: 存了再读
- **WHEN** 设了家和路径点，存档再打开
- **THEN** `/home`、`/warp` 照旧能去

### Requirement: 返回上一处

`/back` SHALL 去最近一次传送之前或死亡的地方，成功后去掉这一步；历史最多 10 步，随存档。空的时候 SHALL 报 `ftbessentials.teleport.history_empty`（红）。死亡的位置 SHALL 在重生时记下。目标被方块占着时 SHALL 就近找能站的地方。

#### Scenario: 传送之后
- **WHEN** 在甲地发 `/home` 到了乙地，发 `/back`
- **THEN** 回到甲地那一格；再等冷却过后发 `/back`，报历史是空的

#### Scenario: 死了之后
- **WHEN** 玩家在甲地死亡、重生，发 `/back`
- **THEN** 在甲地那一格

#### Scenario: 落点被堵住
- **WHEN** 历史里那一格和上面一格都换成石头，周围是空的
- **THEN** `/back` 落在旁边不闷人的地方

#### Scenario: 超过十步
- **WHEN** 历史里加了 11 步
- **THEN** 只留后 10 步

### Requirement: 随机传送和跳到看着的地方

`/rtp` SHALL 在离原点 500 到 25000 格之间随机找陆地，最多 100 次，先反馈 `ftbessentials.rtp.looking`，找到反馈 `ftbessentials.rtp.found`（第几次、坐标）；海洋群系不去；找不到报 `ftbessentials.rtp.failed`（红），留在原地。`/jump` SHALL 到看着的方块上面能站的地方，没看着方块报 `ftbessentials.kit.not_looking_at_block`。

#### Scenario: 随机传送
- **WHEN** 发 `/rtp`
- **THEN** 有两行反馈，玩家离原点的水平距离在 500 到 25000 之间，脚下是地面

#### Scenario: 全是海
- **WHEN** 世界到处是海洋群系，发 `/rtp`
- **THEN** 最后一行是 `ftbessentials.rtp.failed`，水平位置还在原来那一格

#### Scenario: 跳到墙上
- **WHEN** 看着 20 格外一根三格高的柱子的底，发 `/jump`
- **THEN** 玩家站在柱子顶上，历史里没有多出一步

#### Scenario: 看着天
- **WHEN** 看着天发 `/jump`
- **THEN** 报 `ftbessentials.kit.not_looking_at_block`

### Requirement: 改玩家状态的指令

`heal` SHALL 回满血、加饱食和饱和、灭火、清效果；`feed` 只加饱食和饱和；`extinguish` 只灭火。`fly`、`god` SHALL 切换开关并在快捷栏上方提示，重生和重新打开后还在；生存模式关掉 `fly` 时 SHALL 马上不能飞。`speed` SHALL 接受 -100 到 2000 的百分数，0 是去掉，随存档，死后没有。

#### Scenario: 治疗
- **WHEN** 玩家 3 点血、饿着、着火、中毒，发 `/heal`
- **THEN** 血满、饱食 20、不着火、没有效果

#### Scenario: 开了飞行再死一次
- **WHEN** 生存模式发 `/fly`，死亡、重生，走一刻
- **THEN** 仍然能飞

#### Scenario: 加速
- **WHEN** 发 `/speed 100`，再发 `/speed`
- **THEN** 走路是原来的两倍快，第二条反馈 `ftbessentials.speed_boost`，参数里有 100

#### Scenario: 超出范围
- **WHEN** 发 `/speed 2001`
- **THEN** 报 `argument.integer.big`

### Requirement: 随身界面和帽子

`/open anvil`、`/open crafting`、`/open stonecutter` SHALL 打开对应的界面，离开原地也不关。`/enderchest` SHALL 打开末影箱，`/trashcan` SHALL 打开四行的垃圾桶，关上时里面的东西没了。界面的标题 SHALL 是指令给的那个（垃圾桶写"垃圾桶"，不写"箱子"），单人和联机一样。`/hat` SHALL 把主手的东西和头上的对换。

#### Scenario: 随身工作台
- **WHEN** 允许作弊的世界里发 `/open crafting`，走开 20 格
- **THEN** 工作台界面还开着

#### Scenario: 垃圾桶
- **WHEN** 发 `/trashcan`，放进一个石头，关上，再打开
- **THEN** 垃圾桶是空的，物品栏里也没有那个石头

#### Scenario: 垃圾桶的标题
- **WHEN** 发 `/trashcan`
- **THEN** 客户端收到的标题是 `sidebar_button.ftbessentials.trash_can`，界面上写"垃圾桶"

#### Scenario: 戴帽子
- **WHEN** 主手拿着石头、头上是泥土，发 `/hat`
- **THEN** 头上是石头，主手是泥土

### Requirement: 套件

套件 SHALL 能从物品栏 36 格、快捷栏 9 格或看着的容器建，空的报 `ftbessentials.kit.no_items`，重名报 `ftbessentials.kit.already_exists`。领取时放不下的 SHALL 掉在地上；冷却中报 `ftbessentials.kit.on_cooldown`，只能领一次的报 `ftbessentials.kit.one_time_only`。时长 SHALL 是数（可以是小数）加 `s`、`m`、`h`、`d`、`w`，`*` 开头是只能领一次，不写是没有冷却，别的报 `ftbessentials.duration.expected_format`。`give_me_kit` 不到 2 级 SHALL 报 `ftbessentials.kit.no_permission`。套件和领取时间 SHALL 随存档，删套件 SHALL 清掉领取时间。

#### Scenario: 建了再领
- **WHEN** 物品栏有 3 个石头，发 `/kit create_from_player_inv a 5m`，清空物品栏，发 `/give_me_kit a` 两次
- **THEN** 物品栏有 3 个石头，第二次报 `ftbessentials.kit.on_cooldown`

#### Scenario: 没有权限领
- **WHEN** 0 级的执行者发 `/give_me_kit a`
- **THEN** 报 `ftbessentials.kit.no_permission`，物品栏不变

#### Scenario: 物品栏满了
- **WHEN** 物品栏没有空位，领一份套件
- **THEN** 东西掉在玩家旁边，反馈 `ftbessentials.kit.gave_to_players`

#### Scenario: 从箱子建、放进箱子
- **WHEN** 看着放了 5 个石头的箱子发 `/kit create_from_block_inv b`，看着空箱子发 `/kit put_in_block_inv b`
- **THEN** 空箱子里有 5 个石头

#### Scenario: 放不下
- **WHEN** 看着满的箱子发 `/kit put_in_block_inv b`
- **THEN** 报 `ftbessentials.kit.not_enough_space`

#### Scenario: 清冷却
- **WHEN** 套件 `a` 只能领一次、已经领过，发 `/kit reset_cooldown a`，再领
- **THEN** 又领到一份

#### Scenario: 时长写错
- **WHEN** 发 `/kit cooldown a 5x`
- **THEN** 报 `ftbessentials.duration.expected_format`，冷却不变

#### Scenario: 登录时自动发
- **WHEN** 套件 `a` 只能领一次、设了 `set_autogrant a true`，存档后重新打开两次
- **THEN** 第一次打开时得到一份，第二次没有，也没有报错
