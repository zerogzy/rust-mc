# 设计

## D1 受伤的两个入口

原版末影人重写 `hurtServer`：弹射物在 `super` 之前就拦下，别的伤害在 `super` 之后再决定传不传送。引擎受伤有两条路：在表里的（`Mobs::hurt_from`）、正拿出来单独算的（`Mobs::wound`，环境伤害）。两条路开头都问 `incoming_hurt`，返回 false 就当没打中；结尾都调 `after_hurt`，还在无敌时间里、没伤到血的也调，和原版一样（`super` 返回 false 也照样往下走）。

抱着的方块在 `after_hurt` 里发现死了才掉，对应 `dropCustomDeathLoot`。

## D2 目标

`GoalCtx::set_target` 写完目标以后调 `on_set_target`。加速是一个临时的属性修饰符 `minecraft:attacking`，张嘴和盯过的标志在 `EntityFields` 里同步给客户端。

盯人声原版在客户端收到「张嘴」时放，跟着玩家走。这里由服务端在张嘴的那一刻放，条件一样：被盯出来的、离上一次够 400 刻。

## D3 传送的粒子

原版 `levelEvent(2018)` 把目的地相对出发点的差压成一个整数。照样压（`pack_difference`），走现成的 `Show::LevelEvent`，客户端解开后撒 128 颗。

身边一直冒的传送门粒子原版在客户端的 `aiStep` 里放，两颗一刻。引擎的客户端不跑生物逻辑，加一个只管放粒子的入口 `client_tick`，由客户端每刻对看得见的生物调一次。

## D4 三格高

寻路原来最多按两格高算。照 `Mth.floor(getBbHeight() + 1)`，高过两格的按三格算。引擎和现有模组里别的生物都不高过两格，不受影响。
