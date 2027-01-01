# 设计

照 26.3 `world/entity/npc/villager`、`world/entity/ai/behavior`、`world/item/trading`、`world/inventory/MerchantMenu` 和客户端 `MerchantScreen`。底层见 `vanilla-extra-villagers` 的 design.md（下面写「底层 Dn」）。

## D1 交易从哪里读

`villager_trade`、`trade_set` 是数据包文件，用命令那套战利品解释器（`commands/loot`）读：里面的条件、函数、数值提供器都是它已经会的。加两个 `Kind`，世界数据包盖过官方 jar 就跟着有了。

掷出来的一笔是 `sim::trading::MerchantOffer`，存盘和发给客户端都用原版存档那种写法。

物品引擎里没有的，那一笔当掷不出来，另挑一笔；每种物品写一行日志。

## D2 掷交易的时机

掷交易要整个世界（条件里能查实体、位置），生物走一刻时手里没有。所以生物只记一条 `OfferRequest`，`game` 在两个地方办：全部生物走完这一刻、打开对着生物的菜单之前。

原版第一次用到交易时才掷。这里村民一有职业就记，结果一样：每张表有自己的随机序列。

## D3 实体的组件

实体谓词的 `components`、`predicates` 原来一律当没有。实体类可以登记 `component(名字)`，给写成一个 id 的那种组件；村民给 `villager/variant`。

## D4 附加价

`include_additional_cost_component` 只在掷交易时起作用（`Params::trade`），算出的数先记在物品的 `additional_trade_cost` 上，算完价钱去掉。

## D5 村民的数据

一个 `VillagerData` 放职业、衣服、等级、经验、食物、背包、闲话、补货的三个数、交易、正和谁交易。发给客户端的只有衣服、职业、等级、摇头还剩几刻。字段名照原版存档。

闲话按 UUID 记。`Mobs::people` 有在场玩家的编号和 UUID。

## D6 行为

一个原版行为类一个函数，文件按 `VillagerGoalPackages` 的分法：`core`、`work`、`rest`、`social`、`panic`。权重和先后照抄。袭击的三个活动照登记，里面是空的，等袭击线。

## D7 睡床

生物的睡觉放进引擎：`GoalCtx::start_sleeping(pos)`、`stop_sleeping()`，把床标成有人、身子挪到床上、姿势发给客户端。挨打、床没了、天亮由村民的行为叫醒。床的 `occupied` 用 `village-blocks` 的。

## D8 捡东西

实体类登记 `wants_to_pick_up` 和 `pick_up_item`；引擎每刻看碰撞箱外扩 1、0、1 内的掉落物（`Mob.aiStep`），规则 `mob_griefing` 关着不捡。

## D9 交易菜单

用底层 D9 的 `EntityMenu`。打开时照名声算优惠、把玩家记成正在交易；关上时清掉优惠和这个玩家。别人开着时右键不打开。

界面要能滚动、拖滑块：`MenuPainter` 加 `mouse_scrolled`、`mouse_dragged`、`mouse_released`，命名照 `Screen`。选第几笔用按钮的编号发（原版是单独的 `ServerboundSelectTradePacket`，效果一样）。

## D10 性能

`Brain` 比 `Goal` 贵。量 20 只、100 只村民每刻的耗时，和同样多的僵尸比，写进 `bench.md` 报给用户；没有现成的线，不自己定。
