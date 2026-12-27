# mod-commands 规格增量

## ADDED Requirements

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
