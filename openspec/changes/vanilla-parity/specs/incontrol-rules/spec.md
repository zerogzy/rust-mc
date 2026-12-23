# Spec Delta

## MODIFIED Requirements

### Requirement: 玩家操作类规则只取第一条对上的

破坏、放置、左键、右键、玩家每刻这几类规则，SHALL 按文件里的顺序找第一条条件全部满足的规则，只用这一条。它的 `result` 是 `deny` 时，取消这次操作；是 `allow` 或 `default` 时照常。这一条规则写的动作（`message`、`give`、`drop`、`damage`、`fire`、`potion`、`setblock`）SHALL 不论允许还是拒绝都执行。动作在事件里当场生效，之后游戏才接着挖或者还原放下的方块（见 `mod-events` 的「破坏方块事件」「放置事件」），和原模组在事件处理器里直接改世界一样。

#### Scenario: 拒绝并提示

- **WHEN** `breakevents.json` 是 `[{"block": "#minecraft:logs", "helditem": "minecraft:diamond_axe", "result": "deny", "message": "不许砍"}]`，生存模式玩家拿钻石斧挖完一块橡木原木
- **THEN** 原木还在，快捷栏上方提示"不许砍"

#### Scenario: 条件不满足照常

- **WHEN** 规则同上，玩家拿铁斧挖完一块橡木原木
- **THEN** 原木被挖掉，掉出 1 个橡木原木，没有提示

#### Scenario: 只用第一条

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "result": "allow", "give": "minecraft:diamond"}, {"block": "minecraft:dirt", "result": "deny"}]`，玩家挖掉一块泥土
- **THEN** 泥土被挖掉，玩家物品栏多了 1 个钻石

#### Scenario: 拒绝时动作照样执行

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "result": "deny", "give": {"item": "minecraft:diamond", "count": 3}}]`，玩家挖泥土
- **THEN** 泥土还在，玩家物品栏多了 3 个钻石

#### Scenario: 同一格换上的方块被挖掉

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "result": "allow", "setblock": "minecraft:gold_block"}]`，生存模式玩家空手挖掉一块泥土
- **THEN** 那一格是空气；掉出来的是 1 个泥土，没有金块

#### Scenario: 放置规则

- **WHEN** `placeevents.json` 是 `[{"block": "minecraft:dirt", "result": "deny"}]`，玩家分别拿泥土和圆石对着地面右键
- **THEN** 泥土放不下、手里数量不变；圆石放下了

#### Scenario: 放置被拒绝时换上的方块被盖掉

- **WHEN** `placeevents.json` 是 `[{"block": "minecraft:dirt", "result": "deny", "setblock": "minecraft:gold_block"}]`，玩家手拿 64 个泥土，对着 (0,63,0) 石头的顶面右键
- **THEN** (0,64,0) 是空气，手里还是 64 个泥土

#### Scenario: 左键规则

- **WHEN** `leftclicks.json` 是 `[{"block": "minecraft:stone", "result": "deny"}]`，生存模式玩家对着石头按住左键 40 刻
- **THEN** 石头的挖掘进度是 0，石头还在

#### Scenario: 右键规则

- **WHEN** `rightclicks.json` 是 `[{"block": "minecraft:chest", "result": "deny"}]`，玩家空手右键箱子
- **THEN** 箱子的界面没有打开

## REMOVED Requirements

### Requirement: 玩家效果规则按间隔看

**Reason**: 原来按世界的游戏刻算间隔，玩家死了或者在睡觉时不看，和原模组不一样（`ForgeEventHandlers.onPlayerTick` 给每个玩家单独记刻数，死着、睡着照常看）。

**Migration**: 换成本文件新增的「玩家效果规则按每个玩家的刻数看」。`effects.json` 的写法不变；给的时机从"世界游戏刻能被间隔整除"变成"玩家自己的刻数能被间隔整除"。

## ADDED Requirements

### Requirement: 玩家效果规则按每个玩家的刻数看

`effects.json` 里的每条规则有一个间隔 `timeout`（刻，不写时是 20，最小 1）。InControl SHALL 给每个玩家记一个刻数：玩家进世界以后，每触发一次玩家每刻事件加 1，第一刻是 1；死亡、重生不清零（原版 `PlayerList.respawn` 让新玩家沿用旧的实体编号，原模组 `ForgeEventHandlers.tickCounters` 按实体编号记）；不进存档，重新进世界从 1 数起。每一刻 SHALL 只考虑这个刻数能被自己的间隔整除的规则，在它们里面取第一条条件全满足的执行动作。玩家死着、睡着时 SHALL 照常看（原模组 `onPlayerTick` 只排除客户端一侧）。

#### Scenario: 每 20 刻给一次

- **WHEN** `effects.json` 是 `[{"timeout": 20, "give": "minecraft:diamond"}]`，玩家进世界以后连续过了 40 刻
- **THEN** 玩家物品栏多了 2 个钻石

#### Scenario: 进世界第一刻不给

- **WHEN** 规则同上，玩家进世界以后过了 19 刻；然后再过 1 刻
- **THEN** 前 19 刻物品栏里没有钻石；第 20 刻以后有 1 个钻石

#### Scenario: 睡着时照常给

- **WHEN** 规则同上，玩家进世界以后躺在床上睡着，过了 40 刻
- **THEN** 玩家物品栏多了 2 个钻石

#### Scenario: 死着时给的重生后没有了

- **WHEN** 规则同上，玩家进世界以后马上死亡，停在死亡界面过了 40 刻，然后重生
- **THEN** 重生前物品栏里有 2 个钻石；重生后物品栏是空的，地上没有钻石

#### Scenario: 重生后接着数

- **WHEN** 规则同上，玩家进世界以后活着过了 10 刻，死亡，停在死亡界面过了 5 刻，重生，再过 5 刻
- **THEN** 重生后的第 5 刻，物品栏多了 1 个钻石

#### Scenario: 重新进世界从 1 数起

- **WHEN** 规则同上，玩家进世界以后过了 15 刻，保存并退出世界，再打开这个世界，过了 5 刻；然后再过 15 刻
- **THEN** 重新打开后的前 5 刻物品栏里没有钻石；第 20 刻以后有 1 个钻石

### Requirement: give 和 drop 的物品写法

`give` 和 `drop` 的值 SHALL 是一项或者一个数组，每一项照原模组 `Tools.parseStackWithFactor` 读：字符串是物品 id，数量是 1，前面可以带 `权重=`（数字和小数点，如 `"0.5=minecraft:diamond"`）；对象是 `{"item": 物品 id, "count": 整数, "factor": 权重}`，`count` 不写是 1、没有上限，`factor` 不写是 1，`{"empty": true}` 表示什么也没有。`"3 minecraft:diamond"` 这种前面带数量的字符串 SHALL 当作写错的值（原模组没有这种写法），整条规则不生效。数量小于等于 0 的项、`empty` 的项 SHALL NOT 算写错。

#### Scenario: 前面带数量的旧写法不认

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "result": "deny", "give": "3 minecraft:diamond"}]`，玩家挖泥土
- **THEN** 启动时打印的内容里含有 `breakevents.json` 和第 1 条；泥土被挖掉（这条规则不生效），物品栏里没有钻石

#### Scenario: drop 的数量没有上限

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "result": "deny", "drop": {"item": "minecraft:diamond", "count": 100}}]`，玩家挖泥土
- **THEN** 泥土还在；那一格掉出一共 100 个钻石

### Requirement: give 和 drop 有几项时只挑一项

`give` 或 `drop` 只有一项时 SHALL 用这一项。有几项时每次 SHALL 只挑一项，照原模组 `RuleBase.getRandomItem` 按权重随机挑：抽一个 0 到权重总和之间的数，按书写顺序依次看，这个数不大于这一项的权重就挑它，否则减去这一项的权重再看下一项；随机数用事件上下文给的。

#### Scenario: 几项时只给一项

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "give": ["minecraft:diamond", "minecraft:emerald"]}]`，物品栏空着的玩家挖掉 20 块泥土
- **THEN** 物品栏里钻石和绿宝石一共 20 个

#### Scenario: 权重

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "give": ["1=minecraft:diamond", "0=minecraft:emerald"]}]`，物品栏空着的玩家挖掉 20 块泥土
- **THEN** 物品栏里有 20 个钻石，没有绿宝石

### Requirement: give 给物品的做法

`give` SHALL 照原模组 `RuleBase.addGiveAction`：往玩家物品栏里加一份（`mod-events` 的 `InventoryAdd`，超过一组的拆开放）；没有全放进去时，SHALL 在玩家身上（玩家坐标往上 1.05）再掉出完整的一份，不是剩下的那部分（原模组的行为，照搬）。数量小于等于 0 的项、`empty` 的项，给的时候 SHALL 什么也不发生。

#### Scenario: 超过 64 个的拆开放

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 100}}]`，物品栏空着的生存模式玩家空手挖掉一块泥土
- **THEN** 物品栏第 1 格是 64 个钻石，第 2 格是 36 个钻石；地上没有钻石

#### Scenario: 放不全时再掉出一整份

- **WHEN** 规则同上，玩家的物品栏 36 格里 35 格被石头占满、1 格空着，玩家站在 (0.5,64,0.5) 挖掉旁边的一块泥土
- **THEN** 空着的那一格是 64 个钻石；另外掉出一共 100 个钻石，起点在 (0.5,65.05,0.5)

#### Scenario: 一点也放不下

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 3}}]`，玩家的物品栏 36 格全被石头占满，挖掉一块泥土
- **THEN** 物品栏没有变化；掉出 3 个钻石

#### Scenario: 数量是 0 时什么也不发生

- **WHEN** `breakevents.json` 是 `[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 0}}]`，物品栏空着的玩家挖掉一块泥土
- **THEN** 启动时没有打印关于 `breakevents.json` 的出错信息；泥土被挖掉；物品栏里没有钻石，地上也没有钻石
