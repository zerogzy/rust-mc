# 设计

## D1 箭记着自己是哪一支

`Arrow.effect: Option<MobEffectInstance>` 换成 `Arrow.stack: Stack`（原版的 `pickupItemStack`，一支）。`Stack` 是 `Copy`，药水内容跟着组件走。

- 射中给什么效果、什么颜色都从它的 `PotionContents` 算；时长折扣用现成的 `potion_duration_scale`。
- `GoalCtx::add_arrow_effect` 留着，照 `Arrow.addEffect` 往它的 `potion_contents` 加一个自定义效果。流浪者的箭在原版里也是普通的 `arrow` 带着 `potion_contents`，折扣是 1，所以时长不变。
- 扎满 600 刻：换成普通的箭，发一次 20 个粒子。原版每刻看 `inGroundTime >= 600`，换掉以后内容是空的，只有一次。
- `pick_arrows` 的 `take` 从收 `BlockId` 改成收 `Stack`。

`enchantment-effects` 也在改 `arrow.rs`（箭带着射它的弓、着火）。这个变更的代码等它合进 main 以后再写，在它的上面改。

## D2 射中给效果

生物：射伤以后逐个效果给，瞬时效果走 `Mobs` 里药水那条路（`Touch::Instant`，折扣 1，伤害算射箭的人），别的走 `give_effect`。顺序照 `onHitEntity`：先算伤害、击退，再 `doPostHurtEffects`。

玩家：`Mobs::out` 里射中玩家是攒着、由 `Game` 结算的，效果跟在那一箭后面，射伤了才给。`shot_effects` 从「一个效果」改成「那一支箭」，玩家射玩家的 `duel` 也带上。

## D3 颜色和粒子

服务端给箭多同步一个数：药水的颜色，没有药水是 −1（`ID_EFFECT_COLOR`）。换成普通的箭时改成 −1。飞、扎着的粒子由客户端照颜色自己冒，不发包；600 刻那一下是一个实体事件。

单人默认也走同一条同步，不另写。

## D4 合成

`rules/jar.rs` 认 `minecraft:crafting_imbue`：`source`、`material`、`result`。`Rules` 里另放一张表；合成时九格都满、中间是 `source`、周围是 `material` 才算，产出拷 `source` 的 `potion_contents`。配方书里照九格摆法列一条。

官方 jar 的配方按物品名读，`tipped_arrow` 已经会读到，现在只是写一条「不支持」的警告。

## D5 发射器

`dispense_use` 里箭走 `Mobs`：发射器手里只有 `Level`，用 `mob_cmds`（下一次生物更新之前执行）射出去，位置照 `getDispensePosition(source, 0.7, (0, 0.1, 0))`，速度 1.1、散布 6 是默认的 `DispenseConfig`。没有射的人，`pickup` 是 `ALLOWED`。声音是 levelEvent 1002。
