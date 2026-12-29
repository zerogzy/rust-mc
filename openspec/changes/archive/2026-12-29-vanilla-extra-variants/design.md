# 设计

## D1 变种共用一份类

僵尸的 `zombie::class()`、骷髅的 `skeleton::class(bow)`、蜘蛛的 `spider::class()` 是原版父类那一份：Goal、属性、存档字段；变种只写自己重写的（叫声、拉弓、`finalizeSpawn`、打中以后）。骷髅一类的 `RangedBowAttackGoal` 由各种自己给，箭带什么药效、隔多久射一箭都在里面。

## D2 变成另一种

`ConversionTracker` 照 26.3 的同名类：受着影响的刻数到了 N 开始变（`mob_flag::CONVERTING`，身子发抖，客户端看得见），再过 M 刻变完；中途离开水、细雪就从头来，抖着的也不抖了。原版先减 1 再看是不是负数，所以是第 M + 1 刻变完。`GoalCtx::convert_to` 照 `Mob.convertTo`（`ConversionParams.single(keepEquipment = true, preserveCanPickUpLoot = true)`）：在原地放一只新的，抄位置、朝向、速度、是不是小的、名字、穿着、掉落概率，新的不调 `finalizeSpawn`，旧的没了，不掉东西。`Why::Conversion` 是 `EntitySpawnReason.CONVERSION`。

## D2.1 没有 `FloatGoal` 的沉下去

引擎的生物进了水都往上浮（`FloatGoal` 写在走路那一步里）。26.3 的僵尸、骷髅两类没有这个 Goal，会沉到底，尸壳才淹得着。实体类加 `sinks`：不加往上的 0.04，竖直速度照 `travelInWater`、`getFluidFallingAdjustedMovement`。别的种类不变。

## D3 右键生物时实体类自己做的事

`EntityClass::mob_interact` 在各模组的 `interact` 事件之前调，给 `Interaction`：这只生物、拿着什么、放声音、照战利品表掉东西。返回 `Used`，和现成的一样。

## D4 打中以后加效果

原版 `doHurtTarget`、箭的 `doPostHurtEffects` 都是打中且伤到了才加。生物打玩家这一下要等 `Game` 扣了血才知道伤没伤到，所以效果跟着那一下走：`MobEvents::hit_effects`、`shot_effects` 记着是第几下，`Game` 扣了血再加。打生物当场就知道，当场加。

箭的药效在扎了 600 刻后没有（`Arrow.tick`）。原版箭的颜色是不透明的 ARGB，是负数，`TippableArrowRenderer` 判断 `getColor() > 0` 不成立，画的一直是普通的箭；照它画普通的箭。

## D5 样子

沼骸头上的蘑菇是单独的零件，剪过（`mob_flag::SHEARED`）就不画。流浪者、沼骸外面多一层衣服（`SkeletonClothingLayer`），是大一圈的人形网格。焦骸的骨头和破布在一个 64×64 的模型里。尸壳和它的盔甲放大到 1.0625，小尸壳不放大。洞穴蜘蛛是缩到 0.7 的蜘蛛。

沉底的往上游只有两种情况：下一个路点高过一步、就在跟前（`MoveControl.tick`），或者走直线时顶着高一格、站得上去的东西。上岸的 0.3 要照 `isFree` 看高处空着、没有水。所以一格深的水走得出来，两格深、四面是直壁的走不出来，和原版一样。

## D6 水有多深看整个身子

`depth` 原来只看脚那一格，泡在好几格深的水里的生物浮到半路就停了。改成看到头顶，和 `getFluidHeight` 一样；浮在水面上的不变。
