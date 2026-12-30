# 审查记录

## 1～4 组，第 1 次（2026-12-30，对着 `8c83733fa`）

两个只读子代理：一个对照 26.3 和 NeoForge 的源码，一个看稳定性能。都只读代码，没有跑。

| 编号 | 意见 | 处理 |
|---|---|---|
| 源码 1 | 食物自己写 `use` 直接 `startUsingItem`，用满了不加饥饿值 | 采纳：食物改走引擎的吃；测试 `finish_when_time_is_used_up` |
| 源码 2 | `mobInteract` 没调 `super` 返回 `PASS`，引擎照样喂 | 采纳；测试 `refusing_mob_is_not_fed` |
| 源码 3 | `canBeReplaced` 说不能，本来能顶掉的方块还是被顶掉 | 采纳，改引擎，规划会话定的甲方案；测试 `override_wins_over_replaceable` |
| 源码 4 | 飞着的玩家不调 `entityInside` | 同上；测试 `flying_player_is_inside_too` |
| 源码 5 | `stepOn` 找错脚下那一格 | 同上；测试 `step_on_finds_the_supporting_block` |
| 源码 6 | `travel` 没调 `super` 的生物不调 `entityInside` | 同上；测试 `self_travelling_mob_is_inside_too` |
| 源码 7 | 时长是 0 的也该开始 | 采纳，规格原来写反了，照 NeoForge 改；测试 `finish_when_time_is_used_up` |
| 源码 8 | `travel` 的参数没乘目标给的倍速 | 采纳 |
| 源码 9 | 少几个方法，模组调到就 `NoSuchMethodError` | 采纳：补上，不起作用的写进 `debt.md` |
| 源码 10 | 伤害来源只有两种 | 采纳：补上不带凶手的那些 |
| 源码 11 | 重写 `shouldRedstoneWireConnectTo` 没有日志 | 采纳：写一条警告 |
| 源码 12 | `super.playStepSound` 没有声音 | 不改：引擎的生物没有方块的脚步声，写进 `debt.md` |
| 源码 13、稳定 3 | 不是有限数的速度、位置、伤害 | 采纳；测试 `step_on_ignores_non_finite_motion` |
| 稳定 1 | 调了 `super` 以后抛异常，喂两遍 | 采纳；测试 `an_error_after_super_feeds_once` |
| 稳定 2 | 没有自己上下文的回调里能碰到外面正借着的世界 | 采纳：压一项挡住（`Frame::Blank`） |
| 稳定 4 | 极大的有限速度让一刻要看几十亿格 | 不改：引擎别的来路也一样，不是这次带进来的 |
| 稳定 5 | `super.mobInteract` 盖掉模组先用掉的一个 | 采纳 |
| 稳定 6 | 每个事件都拼一次字符串 | 采纳：先看有没有要跳过的 |
