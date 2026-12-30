# 设计

照 26.3 `world/entity/animal/golem/IronGolem`、它的几个 Goal、`world/level/block/CarvedPumpkinBlock`、`util/SpawnUtil` 和客户端 `IronGolemModel`、`IronGolemRenderer`、两个层。

## D1 能不能打谁

`EntityClass::can_attack(f)`：`f(自己, 对方的种类)`，玩家是 None。`GoalCtx::can_attack` 先问引擎的（活着、生存模式），再问它，所以挑目标、还手、出手都管得到。玩家堆的铁傀儡不打玩家，哪只都不打苦力怕。

`NearestAttackableTargetGoal(mustSee = false)` 在引擎里找目标时不看视线，错了：原版的 `targetConditions` 总要看得见，`mustSee` 只管盯上以后看不见了放不放弃。照改；原来没有 Goal 用到 `false`，别的生物不受影响。

## D2 打中以后往上抛

原版打中了才往上加 0.4 ×（1 − 对方的击退抗性）。打生物时当场改它的速度。打玩家要等玩家那边算完受没受伤，所以记在 `Out::hit_lifts`（第几条打击、抛多高），和 `hit_effects` 一样在受伤以后用；玩家的击退抗性在那里读。

## D3 方块被放上

`Registrar::on_place_block(名字, f)`：这种方块在服务端换上时调，不管谁放的（玩家、发射器、命令、末影人），照 `BlockBehaviour.onPlace` 的时机：写进格子以后、通知邻居之前。按方块下标一张表，存在 `Hooks` 里；没人登记时表是空的，写方块只多一次判空；有人登记时（装着 `vanilla_extra` 就是）每次写方块要走 `mod_changed`，多查一次表、看六个邻居，和装了带方块行为的模组一样。原来的方块和新的是同一种时不调（只换了朝向）。

回调里能改世界：改掉了这一格就不再通知邻居（`Level.setBlock` 里 `newState == blockState` 那一句）。

## D4 发射器

`Registrar::dispense_behavior(物品, f)`，照 `DispenserBlock.registerBehavior`：先问登记的，没登记的走引擎原来的。`f` 返回剩下什么，或者没成。雕刻南瓜：前面是空的、放上就能成一只傀儡时放下去；不然没成，南瓜留在发射器里。

## D5 堆法

`BlockPattern.find` 从南瓜那一格起，往三个轴各走 0～2 格当左上角，24 种朝向挨个试。这里照抄这个次序，横着、倒着堆的也认，和原版一样。成了先不通知邻居地把那几格清掉、放碎裂的声音和碎屑，再交一条改生物的命令把它放下，最后通知邻居。

生物在方块写完以后才放进世界，同一刻里看不出差别。

## D6 村民叫铁傀儡

`GoalCtx::try_spawn_mob`，照 `SpawnUtil.trySpawnMob`：试 10 次，每次横着偏 8 格以内，从高 6 格往下找能站的。能站的条件（`LEGACY_IRON_GOLEM`）由模组给，站不站得开由种类自己的检查定；铁傀儡的检查写在它的文件里。放下以后叫 `finalizeSpawn`、放环境声（铁傀儡没有）。

想不想要铁傀儡：一天以内睡过觉，而且最近没见过铁傀儡。村民的 `gossip` 里要 5 只，逃命时每 100 刻看一次，要 3 只。放下以后附近的村民都记上见过。

## D7 挥拳和递花

`attackAnimationTick`、`offerFlowerTick` 在原版两边各数各的，靠事件对上。这里服务端数，每刻随位置一起发，和北极熊站起来一样。声音原版服务端和客户端事件各放一次，听到的是同一下，这里放一次。

## D8 名声

`DefendVillageTargetGoal` 找 10×8×10 以内的村民问玩家的名声，−100 以下就打。村民的闲话按 UUID 记，用 `player_uuid` 对上。

## D9 性能

铁傀儡用老的 Goal 选择器。「找怪物」每次想的时候三分之一的机会扫 16 格以内的生物，和北极熊找玩家一样贵。怪物多一个「找铁傀儡」：`bench_hooks census` 和 100 只僵尸的耗时提交后量，写进 `bench.md`。

## D10 能迈多高

`minecraft:step_height` 原来登记了不用，模组生物都只能迈 0.6 格。铁傀儡、末影人原版是 1 格，改成登记了多少就迈多少；末影人因此也能直接走上一格高的台阶，和 26.3 一样。

## D11 恨过的玩家

`DefendVillageTargetGoal.potentialTarget` 原版从不清掉：村民恨过的玩家，名声好回来了也照样被它追，直到他死了重生或者退出。照搬。

## D12 类上补的几样

`step_volume`（脚步声多响）、`can_spawn_sprint_particle`（走路扬不扬碎屑）、`leash_height`（绳子系多高）写在 `EntityClass` 上，不写的和原来一样。碎屑只在客户端放，生物的速度没有同步，用这一刻挪的距离乘地面摩擦代替。
