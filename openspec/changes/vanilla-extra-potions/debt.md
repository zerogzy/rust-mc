# 欠账

- 寄生（`infested`）挨打时该冒蠹虫：引擎还没有蠹虫（`silverfish`），等这种生物搬进来。
- `/effect give` 给瞬时效果：原版加到身上、下一刻作用，这里当场作用，早一刻。
- 创造模式用玻璃瓶装水、倒水：原版物品栏里没有同样的东西时会多给一个（`ItemUtils.createFilledResult`），引擎的 `Hand::trade` 一直是什么都不给。
- 时长为 -1 的效果在玩家身上下一刻就没了，`/effect … infinite` 用很大的刻数代替；弱的效果藏在强的后面（`hiddenEffect`）引擎没有。都是原来就有的。
