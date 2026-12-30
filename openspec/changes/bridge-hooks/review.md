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

## 整个变更，第 2 次（2026-12-30，对着 `f45674581`）

还是两个只读子代理。

| 编号 | 意见 | 处理 |
|---|---|---|
| 稳定 1 | 生物的回调里引出事件、方块的回调，里面还能碰到外面正借着的那只生物 | 采纳：压方块、事件那一项时，生物那边也压一项空白的；测试 `other_callbacks_hide_the_outer_mob` |
| 稳定 2 | `mobInteract`、`canBeReplaced` 里问物品标签总是假 | 采纳：改看注册表装好没有；测试 `item_tags_work_inside_mob_interact` |
| 稳定 3 | 音调不是数的声音永远放不完，还弄坏整个输出 | 采纳：混音器丢掉这一声；测试 `non_finite_voices_are_dropped` |
| 源码 1 | 重写了 `finalizeSpawn` 的动物，一群里再没有小的 | 采纳：做 `AgeableMob.finalizeSpawn`；测试 `herds_have_babies` |
| 源码 2 | 创造模式飞着的玩家被 `passablefoliage` 拖慢 | 采纳，照原件不管创造模式飞着的；测试 `creative_flight_is_not_slowed`；两份规格跟着改 |
| 源码 3 | 重写了 `canSurvive` 的活板门、台阶，邻居一变就掉 | 采纳；测试 `support_loss_follows_the_vanilla_class` |
| 源码 4 | `hurtServer` 没伤着也返回真 | 采纳；测试 `hurt_server_tells_whether_it_landed` |
| 源码 5～10 | 生成原因、`PASS` 时用掉的东西、死了还接着调、受伤事件的几处次序 | 不改：前两件少见，后面的引擎原来就这样；写进 `debt.md` |
| 源码，小的 | 灯笼、贴着墙的那些，靠着的没了还悬着 | 采纳：Macaw 的火把就是这一类；测试同源码 3 |
| 源码，小的 | 别的引擎原有的差别 | 写进 `debt.md` |

### 真 jar 截图里发现的（2026-12-30 19:40）

- `mcwlights:framed_torch` 点墙放不上：引擎按准确的类名派发放置，不认得 `FaceAttachedHorizontalDirectionalBlock` 的子类，给了默认的「站在地上」，`canSurvive` 说不行。改成灯笼、贴着墙的、`RotatedPillarBlock` 都用桥里原版类自己的 `getStateForPlacement`；测试 `placement_follows_the_vanilla_class`。
- `NoAI` 的猪碰着带刺铁丝不掉血：26.3 `LivingEntity.aiStep` 查身子里的方块不看有没有 AI。引擎补上，飞的生物也一样；测试 `mobs_that_do_not_walk_are_inside_too`。
- `framed_torch` 放下去成了 `iron_framed_torch`：模组登记的是前一个名字，`Properties.setId` 抄成了后一个；桥按 `setId` 找引擎的下标。改成登记时就定下，和原版一样不看 `setId`；测试同上（`miskeyed_peg`）。以前就有，只要在 Java 里算状态就会错。
- 铁轨桥底下的草看不见、露出白的：模组用 `ofFullCopy` 又没写 `noOcclusion`，整格的形状把地面的面挡掉了，原版也这样，不改。

## 新加的几个提交，第 3 次（2026-12-30，`f45674581..93e7b66c3`）

一个只读子代理。没有必须改的，下面五条都是可不改的：

| 意见 | 处理 |
|---|---|
| `super.finalizeSpawn` 以后 `isBaby()` 还是旧的 | 采纳（不加分支）：native 返回现在是不是小的；`herds_have_babies` 里一起断言 |
| 没有 `AgeableMobGroupData` | 不改，写进 `debt.md` |
| `Native.hurtTouching` 的说明过时 | 采纳 |
| design.md 没写没有 AI 的生物、活板门台阶、放下的那几类 | 采纳 |
| 规格没提没有 AI 的、飞的生物 | 采纳 |
