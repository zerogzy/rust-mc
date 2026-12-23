# incontrol-rules Specification

## Purpose

InControl 模组的玩法规则：玩家在 `rules/` 目录里写 json 规则，按条件允许或拒绝破坏、放置、点击、生成，改生物的血量和掉落，定时给玩家加效果。写法和原模组一样。

## Requirements

### Requirement: 规则文件

InControl SHALL 在启动时读一次游戏的规则目录（`rules/`）里的 7 个文件：`spawn.json`、`loot.json`、`breakevents.json`、`placeevents.json`、`leftclicks.json`、`rightclicks.json`、`effects.json`。每个文件的最外层是规则数组，数组里每条规则是一个对象。目录不存在时，SHALL 建好这个目录，并写好这 7 个内容为 `[]` 的文件。

#### Scenario: 没有目录时建好空文件

- **WHEN** 规则目录 `rmc-test-<编号>-rules` 不存在，用它启动 InControl
- **THEN** 目录建好了，里面正好有这 7 个文件，每个的内容都解析成空数组

#### Scenario: 空规则什么也不做

- **WHEN** 7 个文件都是 `[]`，生存模式玩家挖掉一块泥土
- **THEN** 掉出 1 个泥土，玩家物品栏没有变化

### Requirement: 写错的规则不生效，其他照常

一个文件不是合法 json、或者最外层不是数组时，SHALL 跳过这个文件，打印文件名。一条规则里有不认识的键（包括原模组有、这里没有的条件，比如 `biome`）或值写错时，SHALL 只跳过这一条，打印文件名和是第几条（从 1 数），同一个文件里的其他规则照常生效。

#### Scenario: 一条写错

- **WHEN** `breakevents.json` 是 `[{"biome": "minecraft:plains", "result": "deny"}, {"block": "minecraft:dirt", "result": "deny"}]`，玩家挖泥土
- **THEN** 启动时打印的内容里含有 `breakevents.json` 和第 1 条；泥土挖不掉（第 2 条生效）

#### Scenario: 整个文件写坏

- **WHEN** `placeevents.json` 的内容是 `{not json`，其余文件是 `[]`
- **THEN** 启动没有失败，打印的内容里含有 `placeevents.json`，玩家能正常放方块

### Requirement: 文件和事件的对应

`breakevents.json` SHALL 用在玩家破坏方块事件，`placeevents.json` 用在放置事件，`leftclicks.json` 用在左键方块事件，`rightclicks.json` 用在右键方块事件，`effects.json` 用在玩家每刻事件，`spawn.json` 用在原因为自然生成的生物生成事件，`loot.json` 用在生物掉落事件。

#### Scenario: 刷怪蛋不受生成规则管

- **WHEN** `spawn.json` 是 `[{"mob": "minecraft:cow", "result": "deny"}]`
- **THEN** 自然生成不会再生成牛；玩家用牛刷怪蛋照样能放出牛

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

### Requirement: 生成规则可以接着往下看

`spawn.json` SHALL 按顺序看每条规则：条件满足的规则，记下它的动作；它是 `deny` 就记下"拒绝"；它没写 `"continue": true` 就不再往下看。最后有过"拒绝"的，这只生物不生成。生成了的，按记下的每条动作依次改血量（血量 = `healthset` 的值，不写就是原来的血量；再乘 `healthmultiply`，不写就是乘 1；再加 `healthadd`，不写就是加 0），写了 `"nodespawn": true` 的，这只生物不会消失。

#### Scenario: 改血量

- **WHEN** `spawn.json` 是 `[{"mob": "minecraft:cow", "healthset": 4, "healthmultiply": 2, "healthadd": 1, "nodespawn": true}]`，自然生成了一头牛
- **THEN** 这头牛的血量是 9，带着不会消失的标记

#### Scenario: continue 后被后面的拒绝

- **WHEN** `spawn.json` 是 `[{"mob": "minecraft:cow", "healthset": 4, "continue": true}, {"mob": "minecraft:cow", "result": "deny"}]`
- **THEN** 自然生成不会生成牛

#### Scenario: 不 continue 就停

- **WHEN** `spawn.json` 是 `[{"mob": "minecraft:cow", "healthset": 4}, {"mob": "minecraft:cow", "result": "deny"}]`，自然生成了一头牛
- **THEN** 牛生成了，血量是 4

#### Scenario: 数量上限

- **WHEN** `spawn.json` 是 `[{"mob": "minecraft:cow", "mincount": {"mob": "cow", "amount": 3}, "result": "deny"}]`，世界里已经有 3 头活着的牛
- **THEN** 原因为自然生成的牛的生成事件都被取消

### Requirement: 掉落规则全部生效

`loot.json` 里条件满足的规则 SHALL 全部生效，按文件顺序一条一条做：先从掉落列表里去掉 `remove` 写的物品（`"removeall": true` 时全部去掉），再加上 `item` 写的物品，每种的数量在 `itemcount` 写的范围里（`"2-5"` 表示 2 到 5 个，不写是 1 个）。

#### Scenario: 换掉掉落

- **WHEN** `loot.json` 是 `[{"mob": "minecraft:cow", "removeall": true, "item": "minecraft:diamond", "itemcount": "2-2"}]`，玩家杀死一头成年牛
- **THEN** 地上只掉出 2 个钻石

#### Scenario: 两条都生效

- **WHEN** `loot.json` 是 `[{"mob": "minecraft:cow", "removeall": true, "item": "minecraft:diamond"}, {"mob": "minecraft:cow", "item": "minecraft:emerald"}]`，玩家杀死一头成年牛
- **THEN** 地上只掉出 1 个钻石和 1 个绿宝石

### Requirement: 随机条件

规则里的 `random` 条件 SHALL 用事件上下文给的确定性随机数：抽到的数小于 `random` 的值时满足。`random` 为 0 时永远不满足，为 1 时永远满足。

#### Scenario: 0 和 1

- **WHEN** `breakevents.json` 是 `[{"random": 0, "result": "deny"}]`，玩家挖 20 块泥土；再换成 `[{"random": 1, "result": "deny"}]`，玩家挖 20 块泥土
- **THEN** 第一种 20 块都挖掉了；第二种 20 块都还在

### Requirement: 时间、天气、数量条件按世界的实际情况

`time` / `mintime` / `maxtime` SHALL 按一天里的时刻判断，`daycount` / `mindaycount` / `maxdaycount` 按过了几天判断，`weather` 按是否下雨、打雷判断，`mincount` / `maxcount` 按世界里活着的生物数量判断。这些值都来自事件上下文。

#### Scenario: 时刻

- **WHEN** `breakevents.json` 是 `[{"time": "lt(13000)", "result": "deny"}]`，分别在一天里的 6000 刻和 18000 刻挖泥土
- **THEN** 6000 刻挖不掉，18000 刻挖掉了

#### Scenario: 下雨

- **WHEN** `breakevents.json` 是 `[{"weather": "rain", "result": "deny"}]`，分别在下雨时和晴天挖泥土
- **THEN** 下雨时挖不掉，晴天挖掉了

### Requirement: 名字的写法

规则里的方块、物品、生物名字 SHALL 可以带 `minecraft:` 前缀，也可以不带，两种写法效果一样；以 `#` 开头的是标签。

#### Scenario: 前缀可省

- **WHEN** 分别用 `[{"block": "minecraft:dirt", "result": "deny"}]` 和 `[{"block": "dirt", "result": "deny"}]` 作 `breakevents.json`，玩家挖泥土
- **THEN** 两次泥土都挖不掉

#### Scenario: 标签

- **WHEN** `breakevents.json` 是 `[{"block": "#minecraft:logs", "result": "deny"}]`，玩家分别挖橡木原木和白桦原木
- **THEN** 两块原木都挖不掉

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
