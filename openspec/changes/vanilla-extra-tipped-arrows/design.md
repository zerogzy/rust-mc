# 设计

## D1 箭记着自己是哪一支

`Arrow.effect: Option<MobEffectInstance>` 换成 `Arrow.stack: Stack`（原版的 `pickupItemStack`，一支）。`Stack` 是 `Copy`，药水内容跟着组件走。

- 射中给什么效果、什么颜色都从它的 `PotionContents` 算；时长折扣用现成的 `potion_duration_scale`。
- `GoalCtx::add_arrow_effect` 留着，照 `Arrow.addEffect` 往它的 `potion_contents` 加一个自定义效果。流浪者的箭在原版里也是普通的 `arrow` 带着 `potion_contents`，折扣是 1，所以时长不变。
- 扎满 600 刻：换成普通的箭，发一次 20 个粒子。原版每刻看 `inGroundTime >= 600`，换掉以后内容是空的，只有一次。
- `pick_arrows` 的 `take` 从收 `BlockId` 改成收 `Stack`。

`enchantment-effects` 也在改 `arrow.rs`（箭带着射它的弓、着火）。这个变更的代码等它合进 main 以后再写，在它的上面改。

## D2 射中给效果

生物：射伤以后逐个效果走 `put_effect`（刚被这一箭射死的也给，不看死活），瞬时的也一样（`LivingEntity.addEffect`，不是 `applyInstantaneousEffect`）：加上 1 刻，下一次走效果时 `applyEffectTick`，伤害种类是没有来源的 `magic`，不算射箭的人打的。顺序照 `onHitEntity`：先算伤害、击退，再 `doPostHurtEffects`。

玩家：`Mobs::out` 里射中玩家是攒着、由 `Game` 结算的，效果跟在那一箭后面，射伤了才给。`shot_effects` 一支箭可以有几条；玩家射玩家的 `duel` 从 `Dart` 上带的那一支箭算。

## D2b 生物的无敌时间

箭伤以后瞬时效果在下一刻作用，还在无敌时间里，靠的是「更重的一下补差额」。玩家早就有（`Player::hurt_in` 的 `last_hurt`），生物没有：无敌时间里一律不受伤，伤害之箭、对亡灵的治疗之箭就没有用。`Mob` 加 `last_hurt`，`hurt_taken` 和 `wound_taken` 两条路都照 `hurtServer`。所有生物、所有伤害都变，不只是箭；和原版一样，没有要用户定的偏差。

## D3 颜色和粒子

服务端给箭多同步一个数：药水的颜色，没有药水是 −1（`ID_EFFECT_COLOR`）。换成普通的箭时改成 −1。飞、扎着的粒子由客户端照颜色自己冒，不发包；600 刻那一下不另发事件：客户端看到颜色从有变成 −1，就照原来的颜色冒 20 个（原版的事件 0 也只在这时发）。贴图照 `TippableArrowRenderer` 比 `getColor() > 0`：颜色带着最高 8 位发，算出来的都是负数，所以药箭、流浪者的箭飞着扎着都是普通箭的样子，只有 `custom_color` 没写最高 8 位的用 `arrow_tipped`（原版就是这样，照搬）。

颜色在单人里也走这一条。位置不是：单人的房主跟踪范围不限，每刻收位置，不收速度，自己不飞。所以他的位置包里带上箭的朝向和扎着没有（字段本来就有，别的东西发 0），客户端对不自己飞的箭照它摆；从没扎着变成扎着时开始抖，第一次见到就扎着的不抖。

## D4 合成

`rules/jar.rs` 认 `minecraft:crafting_imbue`：`source`、`material`、`result`。`Rules` 里另放一张表；合成时九格都满、中间是 `source`、周围是 `material` 才算，产出拷 `source` 的 `potion_contents`。配方书里照九格摆法列一条。

官方 jar 的配方按物品名读，`tipped_arrow` 已经会读到，现在只是写一条「不支持」的警告。

## D5 发射器

`dispense_use` 里箭走 `Mobs`：发射器手里只有 `Level`，排在 `Level` 里，下一次生物更新之前放进去，位置照 `getDispensePosition(source, 0.7, (0, 0.1, 0))`，速度 1.1、散布 6 是默认的 `DispenseConfig`。没有射的人（编号 0），`pickup` 是 `ALLOWED`，伤害种类是 `arrow`，凶手是那支箭自己（`arrow(this, this)`），死亡消息里写箭。物品行为加 `is_arrow`（`ArrowItem`）：弓认它当弹药，发射器照它射箭。声音是 levelEvent 1002。
