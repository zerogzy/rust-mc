# commands-world-rules Specification

## Purpose

原版 26.3 的 `/clone`、`/forceload`、`/spreadplayers`、`/worldborder` 四条命令：语法、结果、返回值和报错都照原版，以及强制加载的区块怎么加载和走刻。

## ADDED Requirements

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
