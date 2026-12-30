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

## 场景对照

`hooks` 是 `scenario_compat_bridge_hooks.rs`，`mobs` 是 `scenario_compat_bridge_mob_hooks.rs`，`damage` 是 `scenario_compat_bridge_damage.rs`。

| 需求 | 场景 | 测试 |
|---|---|---|
| 没重写的不进 JVM | 什么都没重写 | `hooks`、`mobs` 的 `nothing_overridden_stays_out_of_jvm` |
| | 抛异常 | `hooks::throwing_can_survive_counts_as_not_overridden`，`mobs::throwing_methods_count_as_not_overridden` |
| 能不能待在这里 | 悬空放不下 | `hooks::hanging_block_cannot_be_placed` |
| | 支撑没了 | `hooks::block_goes_when_its_support_goes` |
| | 带比较器输出的门 | `hooks::comparator_door_survives_like_vanilla_door` |
| 能不能被顶掉 | 叠层 | `hooks::layers_stack_only_with_themselves` |
| 玩家拆之前 | 多掉一份 | `hooks::player_will_destroy_drops_extra` |
| | 不是玩家拆的 | `hooks::explosion_does_not_call_player_will_destroy` |
| | 栅栏的子类 | `hooks::fence_subclass_player_will_destroy` |
| 身子在方块里 | 带刺的栅栏 | `hooks::barbed_fence_hurts_player_and_pig` |
| | 客户端先走一遍 | `hooks::barbed_fence_on_predicting_client` |
| 踩上去和摔上去 | 踩着、摔上去 | `hooks::step_on_every_tick`、`fall_on_once_with_distance` |
| 红石信号 | 点亮红石灯、隔着一格的强信号、楼梯给信号 | `hooks::signal_lights_lamp`、`strong_signal_passes_through_stone`、`stairs_subclass_gives_signal` |
| 摆着时的动静 | 火苗 | `hooks::animate_tick_adds_particles` |
| 遮光用自己的形状 | 屋顶 | `hooks::roof_blocks_light_like_slab` |
| 按住使用的物品 | 拉弓、用到头 | `hooks::release_after_twenty_ticks`、`finish_when_time_is_used_up` |
| 按物品算的名字 | 随组件变的名字 | `hooks::name_follows_stack_data` |
| 生物的每刻和移动 | 先后、不许动 | `mobs::three_methods_once_per_tick_in_order`、`empty_travel_stays_put` |
| 生物出生 | 出生时定样子 | `mobs::finalize_spawn_sets_variant_once` |
| 右键生物 | 用掉 | `mobs::stick_glows_and_wheat_is_eaten` |
| 生物的声音 | 小声 | `mobs::quiet_mob_with_pig_steps` |
| 受伤和死亡事件 | 取消伤害、改伤害、不死 | `damage::cancelled_damage_does_nothing`、`both_events_change_the_damage`、`cancelled_death_keeps_both_alive` |
| 收得到取消了的事件 | 改回来 | `damage::receiver_uncancels_the_event` |
| 在树叶里（passable-foliage） | 创造模式飞着 | `passable_foliage.rs::creative_flight_is_not_slowed` |

需求正文里没有单独场景的句子，测试的说明里写着「需求正文」。

## 变异检查（2026-12-31，对着合并 main 以后的 `226065eb4`）

一次只去掉一处，跑 `hooks`、`mobs`、`damage` 三个测试程序。每一处都让守着它的那条测试失败：

| 去掉的 | 失败的测试 |
|---|---|
| 重写的 `canBeReplaced` 说了算 | `override_wins_over_replaceable` |
| 飞着的玩家也查身子里的方块 | `flying_player_is_inside_too` |
| `stepOn` 用 `on_pos(0.2)` | `step_on_finds_the_supporting_block` |
| 自己写 `travel` 的生物也查 | `self_travelling_mob_is_inside_too` |
| 没调 `super.mobInteract` 就不喂 | `refusing_mob_is_not_fed` |
| `super` 以后出错只喂一次 | `an_error_after_super_feeds_once` |
| 不是有限数的速度不理 | `step_on_ignores_non_finite_motion` |
| 用到头（剩 0 刻）还给 `finishUsingItem` | `finish_when_time_is_used_up` |
| `Properties.replaceable()` | `replaceable_property_reaches_the_engine` |
| 一群里 5% 是小的 | `herds_have_babies` |
| `mobInteract` 里问物品标签 | `item_tags_work_inside_mob_interact` |
| 台阶、活板门不问 `canSurvive` | `support_loss_follows_the_vanilla_class` |
| 灯笼、贴墙的支撑没了会掉 | `support_loss_follows_the_vanilla_class` |
| 编号来自登记，不来自 `setId` | `placement_follows_the_vanilla_class` |
| 原版类自己的放法 | `placement_follows_the_vanilla_class` |
| 没有 AI 的、飞的生物也查 | `mobs_that_do_not_walk_are_inside_too` |
| `hurtServer` 照实返回 | `hurt_server_tells_whether_it_landed` |

另外两处一次关掉一片：不认任何重写，`hooks`、`mobs` 里 46 条失败；不登记受伤和死亡的三个事件，`damage` 里 5 条失败。

## 真客户端（2026-12-31，合并以后的 `226065eb4`，单人，10 张）

- 手拿 `framed_torch` 点地、点墙各放一个，放下去的都还是 `framed_torch`：`/fill … replace mcwlights:framed_torch` 把两个都换成了金块。
- 石头屋子盖 `mcwroofs:oak_planks_roof`，里面和盖橡木台阶、橡木楼梯一样黑，没盖时是亮的。天花板上有一条细亮边：jar 里那个模型斜着的一条木板转 22.5 度以后比方块底面低 0.15 像素，是模组自己的样子。

## 真客户端，全部场景（2026-12-31，合并 `level-identity` 以后，单人 114 张、专用服务器 38 张）

程序是 CI 编的 `3f253c751`，代码和合并提交 `5c6a6881a` 一样（只差两份归档文档）。每一张都看过。

| 场景 | 单人 | 服务器 | 看到的 |
|---|---|---|---|
| Macaw 的火把、提基火把、烛台、灯笼 | 白天 8、半夜 8、近看 24 | 半夜 8 | 火苗和烟每张都在动；灵魂提基火把是青色的；灯笼没有粒子，和 jar 里写的一样 |
| 提基火把、框架火把放在哪 | 6 + 5 | 墙 2 | 提基火把点墙不放，手里数量不变；框架火把点天花板不放，点墙、点地放得下；服务器上墙没了火把跟着没 |
| 放下去的还是 `framed_torch`；屋顶下的光 | 10 | — | 两个都是；Macaw 屋顶下和台阶、楼梯下一样黑 |
| 铁轨桥 | 15 | 2 + 6 | 插红石火把以后灯亮、红石线连上；拆掉以后灯灭，掉火把和桥 |
| 带刺的栅栏 | 23 | 8 + 8 + 2 | 玩家每次掉 2 点；没有 AI 的猪发红、死掉、掉猪排 |
| 车库门、阳台栏杆掉的东西 | 15 | 2 | 1 扇车库门；3 个阳台栏杆（服务器上捡起来数的） |

## 全量测试（2026-12-31，`0afdf0a97`，合并了 main `40279d914`）

- CI 52829235096：编译和测试都过。本机那一半：全部通过。
- 合并盾牌以后 CI 查出一处：受伤事件里改了伤害，`Pre`、`Post` 看到的原来的伤害跟着变（`both_events_change_the_damage` 失败）。是盾牌那次调了先后带进 main 的，已修（`0afdf0a97`）。
- 真客户端的截图是在合并盾牌以前的 `3f253c751` 上看的，盾牌那次没有动这里看的东西，没有重拍。
