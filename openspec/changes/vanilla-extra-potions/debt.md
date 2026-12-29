# 欠账

- 寄生（`infested`）挨打时该冒蠹虫：引擎还没有蠹虫（`silverfish`），等这种生物搬进来。
- 创造模式用玻璃瓶装水、倒水：原版物品栏里没有同样的东西时会多给一个（`ItemUtils.createFilledResult`），引擎的 `Hand::trade` 一直是什么都不给。
- 时长为 -1 的效果在玩家身上下一刻就没了，`/effect … infinite` 用很大的刻数代替；弱的效果藏在强的后面（`hiddenEffect`）引擎没有。都是原来就有的。
- 引擎还没有的原版效果（凋零、飘浮等）写进 `custom_effects` 时提示文字和颜色里看不到，存档里原样留着。
- 提示文字的时间按每秒 20 刻算，不看 `/tick rate`；`tooltip_display` 组件引擎没有；实体标签不读数据包改过的（史莱姆免疫渗浆写在代码里）。
- 渗浆、编织身上冒的是普通药水粒子，原版是粘液球、蜘蛛网的碎屑（`item_slime`、`item_cobweb`）：客户端还没有这两种粒子，和死的时候做的事一起做（`mob-effect-behaviour`）。
- 瞬间伤害的死亡消息都是 `magic`；别人扔的该是 `indirectMagic`，在扔药水的变更里加。
- 森罗物语：酒馆的雪克杯只认水瓶；原模组里放别的药水会带上药水的效果（`CocktailEffectHelper.collectFromStorage`）。
- 兼容桥的 `ItemStack.java` 还把水瓶当成 `minecraft:water_bottle`，已经在留言板告诉兼容桥那条线。
- 模组 jar 战利品表里 `set_random_potion` 的 `options` 写成标签时还不认（报错跳过这个函数），命令里的认。
