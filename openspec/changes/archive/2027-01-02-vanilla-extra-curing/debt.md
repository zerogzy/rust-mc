# 留下的

- 绑定诅咒的盔甲治好以后留在村民身上（放进它的物品栏）：等附魔那条线。
- 僵尸破门、踩海龟蛋：记在归档的 `vanilla-extra-mobs` 的 `debt.md`。
- 穿过村子时，`CanBreakDoors` 是真的僵尸也当走不过关着的木门；原版走一次以后寻路就一直把木门当能过的（`setCanOpenDoors(true)`），会去顶门。等破门一起做。
- 数据包的进度用 `cured_zombie_villager` 又写了 `zombie` 条件的不会完成：结算时那只已经不在了。原版自带的那条没有条件，照常。
- `MoveThroughVillageGoal` 这一刻找路的份额用完时不走，过一会儿再挑；原版没有份额。
- 小僵尸村民的声音高 1.5 倍，原版是 2 倍；`/summon` 只写 `VillagerDataFinalized` 不写 `VillagerData` 的照没写算。都是 `vanilla-extra-zombie-villager` 留下的。
- 围攻的僵尸照原版在原点算区域难度：原点没加载时原版不算月相和住了多久，这里照算，装备好一点点。
- NeoForge 在围攻挑好地方时发可以取消的 `VillageSiegeEvent`，这里没有：模组拦不住围攻。
- 变身时骑着的、被骑着的都断开（引擎没有船和矿车，只有 `/ride` 看得到）；5 秒内被玩家打过的那份记录不带过去，马上又死了时不算玩家打死的。
- 明写着 `PersistenceRequired` 的村民变过去以后照样会消失：引擎的 `KEEP` 分不出是写的还是放出来时标的。
- 变过去的声音从村民那里出，原版从打死它的僵尸那里出，差一两格。
- 金苹果对着没有虚弱的僵尸村民右键，手会挥一下；原版是 `CONSUME`，不挥。
- `ZombieVillager.setVillagerData` 换职业时丢掉交易：没有哪条路会改僵尸村民的职业，没写。
- 附近没有别的生物在走 `NavPath` 时，僵尸刚走起来的那一刻里放的方块没人记，要等它看出走不动（100 多刻）才停；原版马上重新找路。
