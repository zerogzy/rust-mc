# 设计

照 26.3 `world/entity/monster/zombie/{Zombie,ZombieVillager}`、`ai/goal/MoveThroughVillageGoal`、`ai/village/VillageSiege`。

## D1 打死一只时

`EntityClass::killed_entity(f)`，`f(死的那只的 GoalCtx, 打的那只) -> bool`。上下文给死的那只，不给打的那只：打的那只这一刻正拿在手里单独算，引擎里取不到它；要变身的是死的那只，`convert_to` 正好用在它身上。原版要打的那只的只有随机数和「是不是静音」。

在 `Mobs::strike` 里死亡事件之后、掉东西之前调，只有打的是生物才调。事件取消了死亡的不调。

## D2 变身带不带装备

`convert_to` 现在总是带装备（`ConversionParams.single(this, true, true)`）。加一个 `convert_to_bare`，不带装备；`GoalCtx::drop_preserved_equipment` 把一定会掉的（掉落机会大于 1，捡来的）放到地上。两种变身都不带骑着的、自定义数据，和现在一样。

## D3 治好

喂金苹果时记下治的人和刻数，去掉虚弱，出声；力量在它自己的下一刻加，因为右键那里没有世界。原版的力量等级是 `min(难度 − 1, 0)`，和平以外都是 0。

倒数写在 `tick` 里、在 `super.tick` 之前。发抖用现有的 `CONVERTING` 标志，画的那一边已经认它。

变回来以后村民第一刻自己建 `Brain`，不用再叫 `refreshBrain`。样子按 `finalized` 带过去，没定的照脚下的群系定。治的人不在线时没有名声。进度 `cured_zombie_villager` 一起报。

## D4 字段

`ZombieData` 是僵尸、尸壳、僵尸村民共用的，加一个 `Option<Box<Carried>>` 放交易、闲话、经验和倒数，别的僵尸不占地方。交易和闲话的读写用村民那一份。

## D5 不消失

`custom_persistence`：在变、有经验的不消失。原版这两种是 `removeWhenFarAway`，不占怪物名额的算法和 `requiresCustomPersistence` 不同：它们照样算进名额。这里看引擎怎么数，数错的记在 `debt.md`。

## D6 穿过村子

Goal 写在 `mods/vanilla_extra`，兴趣点用 `GoalCtx::poi`。僵尸不会破门，所以路过木门就停在门口（原版 `canDealWithDoors` 是假的那一条）。

## D7 围攻

挂在 `on_level_tick`，状态按世界放在回调里，不存盘，和原版一样。抽签在 18000 刻那一刻，跳过了那一刻就没有这一夜。

原版 `trySpawn` 先叫 `finalizeSpawn` 再摆位置，所以难度按原点那一格算。引擎按区域算难度时原点那一格没有住过人的加成；照搬这个次序。

## D8 性能

僵尸多一个找村民的目标 Goal 和一个穿村子的 Goal。穿村子只在离村子 6 个区段以内才找兴趣点，先查区段距离表。`bench_hooks villagers` 量 100 只僵尸，夜里有村子（僵尸穿村）和没村子（僵尸闲逛）各一次，写进 `bench.md`。

没有 `Brain` 的生物用 `move_along` 走着路时，照样每刻 `tick_navigation`：看走没走动，路上的方块变了重新找。只在真走着时算。
