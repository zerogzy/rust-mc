# 设计

源码都在 `reference/原版源码-26.3`：`throwableitemprojectile/{AbstractThrownPotion,ThrownSplashPotion,ThrownLingeringPotion}`、`AreaEffectCloud`、`ThrowablePotionItem`、`LivingEntity.tickEffects`、`LevelEventHandler`。

## 目标和不做的

目标见 proposal.md。不做的除了那里写的，还有：命令和数据包造的云的 `custom_particle`（引擎没有粒子参数的通用编码，读到时原样存着，按药水的颜色画）。

## 决定

### D1 谁被溅到

用 `Level::bodies`（玩家和生物都在里面，带编号和碰撞盒），一套算法管两种。药水的盒子放在撞上的点，和目标的盒子（外扩 `computeMargin`）之间的距离不到 4 格的算，强度 `1 - 距离/4`。26.3 没有"正砸中的算 1"这个特例：砸中时两个盒子挨着，距离本来就是 0。`sim::thrown::splash` 和 `Event::Splash` 只管玩家、按脚下的点算距离，是给酒馆的酒瓶用的，照旧。

`Level::touch` 交一件事（加效果、瞬时作用一次、泼水），玩家的这一刻结算，生物的在它们下一次更新之前做。瞬时的带强度和扔的人；别的时长乘强度、乘 `potion_duration_scale`、加 0.5 取整，不到 20 刻（含）的不给。

### D2 撞上时知道什么

`ThrownHit` 加 `by`（扔的人）、`face`（砸到方块的哪一面）、`age`（飞了几刻，算 `computeMargin`）。灭火要 `face`：灭那一面外的一格、撞到的那一格、外面那格的四邻。没有行为读它们的模组不用改。砸到实体时撞上的点原来是这一步的终点，改成线段进到盒子的那一点，几个都碰到时取最近的（`ProjectileUtil.getEntityHitResult`）；番茄、酒瓶跟着变准。伤害是 `indirect_magic`，凶手是扔的人。

### D3 碎裂的声音和粒子

服务端发 1053 / 1054（声音）和 2002 / 2007（粒子），数是颜色，瞬时的用后一种，照 `AbstractThrownPotion.onHit`。现在 2002 的数是物品编号，酒馆的酒瓶靠它定碎渣和颜色；改成酒馆自己算好颜色发，碎渣用喷溅药水的贴图，没装原版扩展模组时用玻璃瓶的。酒馆的源码（`DrinkBlockItem.makeThrownPotion`）造的是原版的 `ThrownPotion`，颜色是瓶里所有效果混出来的，所以这样改以后和原版更近；画面比一张图。

### D4 云放哪

`Level::clouds: Vec<Cloud>`，和 `thrown` 一样编号、一样走 `sync/object.rs`，类型 8。客户端只拿到半径、颜色、等不等，每刻自己冒粒子（`clientTick`），不占带宽；半径每刻都在变，服务端不每刻发：发出现时的半径、每刻变多少和这时的刻数，客户端自己减，被用掉一次（半径跳了）才再发。

每 5 刻查一次云里有谁，只看 `bodies` 里和云的盒子相交的；没人的云只做一次盒子比较。

### D5 存档

云存进维度的存档，键照原版（`Age`、`Duration`、`WaitTime`、`ReapplicationDelay`、`DurationOnUse`、`RadiusOnUse`、`RadiusPerTick`、`Radius`、`Owner`、`potion_contents`、`potion_duration_scale`、`custom_particle`）。已经起过作用的名单不存，原版也不存。飞着的药水不存，和引擎里别的扔出去的东西一样，记进 debt.md。

### D6 身上的粒子

`effect_puffs` 去掉只看模组效果的条件，和生物用同一个函数。概率 1/4，隐身的 1/15；身上的效果全是 `ambient` 时再乘 1/5。引擎在服务端抽、发给看得见的人（自己也收到），不照原版同步粒子列表让客户端抽：生物身上的已经这么做，结果一样。

`ambient` 引擎原来没有，加成效果的第三个开关，随存档（单独一栏，旧存档照读）和联机。引擎还没有信标，现在只有药水的 `custom_effects`、`/data` 给得出来。

12-24 `mod-effects-particles` 的 Non-Goal 5（"要不要冒由用户定"）由此定下：照原版冒。`mod-particles` 的「效果冒的粒子」整条换成新名字的「身上的效果冒粒子」，因为有一个场景反过来了。

### D7 生物扔

`GoalCtx::throw_item(item, velocity, gravity)`，扔的人是那只生物。袭击的女巫用它。

### D8 死的时候

照 `WeavingMobEffect`、`OozingMobEffect`、`WindChargedMobEffect` 的 `onMobRemoved`（只在被杀时）。渗浆的史莱姆、蓄风的风爆由装着的模组决定有没有；没有对应生物或爆炸时什么都不做。

## 风险

- 改 2002 的数会改到酒馆的画面：D3 的对照图。
- 200 瓶同时飞、50 朵云：每瓶每刻对所有 `bodies` 做线段检查，原来就这样；先量，慢了再加网格。
