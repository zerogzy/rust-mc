# 审查记录

## 截图：原版 26.3 该显示什么（任务 5.2，看图之前写的）

依据 `ThrowablePotionItem`、`ThrownItemRenderer`、`LevelEventHandler.potionSplashParticles`、`SpellParticle`、`AreaEffectCloud.clientTick`、`LivingEntity.tickEffects`、`WeavingMobEffect`、`WindChargedMobEffect`。

1. 扔出去：平视时瓶子先往斜上方飞、再落下，落在前面 5～6 格；瓶子一直朝着镜头，药液是药水的颜色；刚出手的一瞬间不挡在眼前。扔完手里没有了。
2. 碎了：几片瓶子渣，加 100 个小漩涡粒子从碎的地方往四周散开、往上飘，一秒左右就没了；颜色是药水的，每个深浅不同（0.75～1）。治疗是红的 `F82423`（用 `instant_effect` 的贴图），迅捷是浅蓝的 `33EBFF`。夜里粒子比周围亮不亮照 `SpellParticle` 的光照：不自己发光。
3. 药水云：碎了以后先 10 刻等着，只在中间冒一点；然后铺开成半径 3 的一片，贴着地冒药水颜色的漩涡，一点点缩小，约 25 秒没了。踩进去的人得到效果，圈子小一截。
4. 自己身上有效果：第一人称能看到身边偶尔冒一个药水颜色的漩涡，第三人称在身体各处冒，不多。喝和被溅到一样。
5. 专用服务器上另一个客户端看到同样的瓶子、碎裂、云，身上的粒子也看得见；颜色和自己看到的一样。
6. 编织的牛死了 20 刻以后，周围一格内多出 2 到 3 个蜘蛛网，每个冒一团白烟；蓄风的牛死了炸开一团白色的风，不破坏地面，旁边的鸡被推开；渗浆冒两只中等的史莱姆。
7. 酒馆的燃烧瓶、酒瓶碎掉的样子和改之前一样（颜色换成照原版混）。

看图结果（客户端是 CI 编的快照 `c8e49987e`，`--offscreen --preset 上次`；单人是默认的走法，服务端在自己的线程上；专用服务器上 Alice 扔、Bob 看）：

| 条 | 拍了什么 | 结果 |
| --- | --- | --- |
| 1、2 | 平视扔治疗 12 帧（隔 120 毫秒），脚下扔迅捷 10 帧，夜里扔治疗 10 帧 | 对得上。第一帧瓶子不挡眼；碎片是几粒灰白的小点；有几个漩涡是黑的，只露出地面上的半截：它们的中心落到了地面以下，原版的光照也取中心所在那一格（`Particle.getLightCoords`），方块里是 0，一样是黑的 |
| 3 | 扔滞留型夜视 12 帧（隔 150 毫秒），再隔 5～7 秒拍 4 张 | 对得上：先只有中间一点（夹着白的），铺开，越来越小，25 秒后没了 |
| 4 | 第一人称 4 张、第三人称 4 张 | 对得上 |
| 5 | Bob 拍 50 张，Alice 拍 9 张 | 瓶子、红色和黄绿色的碎裂、云都在同一个地方、同样的颜色；Alice 身上的浅蓝漩涡 Bob 看得见 |
| 6 | 三种效果的牛各一只，编织、蓄风各拍 8 帧，渗浆 1 张；带迅捷的苦力怕点着 | 编织留 3 个网；蓄风的风是一圈圈的白环，鸡被推出画面，地面没破；两只中等史莱姆；苦力怕炸出的坑上留下浅蓝的云 |

## 源码对照（任务 2.4、3.3、4.2）

两个只读子代理拿 26.3 源码逐条对过，找到的都改了：在水里慢得更快、从盒子里面出发的穿过去、死了的不用掉云、苦力怕留云、风爆和爆炸是加速度不是换速度、一起死时的生物上限。不做的记在 `debt.md`。

## 统一审查第 1 轮

功能审查：38 个场景都有测试（对照表见下），没有崩溃。

| 意见 | 处理 |
| --- | --- |
| 1. 跑着扔的速度跟着网络抖：服务端一刻收到两步就加两倍，没收到就不加 | 采纳：记最近报来的那一步（`Player::reported`），两刻没有报就当停了 |
| 2. 在场的都在旁观时，云和喷溅碰不到生物 | 采纳：`list_bodies` 不再要求有不旁观的人 |
| 3. 没有主人的药水杀了人，死亡消息缺凶手 | 采纳：照原版写药水、药水云的名字 |
| 4. 死了的人马上松开石头压力板 | 采纳：刚死的也压着 |
| 5. 没有主人的水溅到末影人，多传送一回 | 采纳：走药水那一支 |
| 6.（怀疑）一直有的效果会被同级的有限时长换掉 | 查过 `isShorterDurationThan`，属实，采纳 |

稳定性能审查：

| 意见 | 处理 |
| --- | --- |
| 1. 协议版本没加 | 采纳：合最新的 main 时改成 51（49、50 给了旗帜和盾牌、村民） |
| 2. 风爆对世界里每个人和生物都打射线 | 采纳：够不着的不量；爆炸对玩家也一样 |
| 3. 身上的粒子发到 512 格，客户端 32 格外又不放，30 个有效果的就占满带宽目标 | 采纳：`entity_effect` 只发 48 格。照原版只同步粒子列表、客户端自己抽更省，记进 `debt.md` |
| 4. 云的跑分里云会用光 | 采纳：没了就补 |
| 5. 主人不在的云每刻把人找一遍又一遍 | 采纳：只扫一遍 |
| 6. 每个连接都复制一遍云，连同作用过谁 | 采纳：不带那张表 |
| 7. 有人进出的那一刻，露出几成会错一位 | 采纳：人和生物一起重排 |
| 8. 存档、包里刻数太大会溢出；`CloudData` 缺一个键整个读不了 | 前一半采纳：存档的夹住，包里的不收。后一半不改：键都是同一个版本自己写的，别的几种存法也这样 |

### 场景和测试对照

`vanilla_extra` 指 `mods/vanilla_extra/tests/scenario/`，`client` 指客户端里的场景测试。

| 场景 | 测试 |
| --- | --- |
| 扔出去 | vanilla_extra `thrown_potions::throwing` |
| 扔进水里 | `water_slows_it_down` |
| 跑着扔 | `running_adds_to_the_throw` |
| 网络抖动时跑着扔 | game `player_movement::报来的步子算走多快` |
| 发射器射药水 | `dispenser_shoots_it` |
| 生物扔的 | `thrown_by_a_mob` |
| 正砸中 | `direct_hit`、`point_blank_hit_is_full_strength` |
| 离两格 | `two_blocks_away` |
| 离得远不给 | `too_far_or_too_short` |
| 亡灵反过来 | `healing_hurts_zombies` |
| 灭火 | `water_puts_out_fires`、`water_puts_out_what_it_hits` |
| 伤末影人 | `water_hurts_endermen_and_soaks_the_burning`、`endermen_dodge_water_once` |
| 别的药水不灭火 | `other_potions_leave_fires_alone` |
| 另一个客户端看见 | client `others_see_a_splash_potion_break`、`splash_events_reach_the_client` |
| 留下云 | vanilla_extra `clouds::leaves_a_cloud` |
| 自己散掉 | `fades_away` |
| 等的时候不起作用 | `waits_first` |
| 用一次缩一圈 | `shrinks_when_used` |
| 隔 20 刻再给 | `every_twenty_ticks` |
| 用光了 | `used_up` |
| 死了的不用掉 | `the_dead_do_not_use_it` |
| 苦力怕留下的 | `creepers_leave_one` |
| 只有旁观的玩家在场 | `works_with_only_a_spectator_around` |
| 存了再读 | client `clouds_come_back_the_same` |
| 另一个客户端看到（云） | client `others_see_the_cloud_shrink` |
| 编织 | vanilla_extra `effect_behaviour::weaving_leaves_cobwebs` |
| 规则关着不放网 | `no_cobwebs_without_griefing` |
| 渗浆 | `oozing_leaves_slimes` |
| 消失的不算 | `only_when_killed` |
| 蓄风推开周围的 | `wind_burst_pushes_the_exposed`、client `a_burst_adds_to_a_runner` |
| 旁观的玩家不被推 | `wind_burst_beside_a_spectator`、`explosion_beside_a_spectator` |
| 苦力怕炸开也算 | `exploding_creeper_counts_as_killed` |
| 一起死不超过上限 | `dying_together_minds_the_crowd` |
| 走过蜘蛛网 | `weaving_walks_through_cobwebs` |
| 模组效果冒自己颜色的粒子、关掉粒子就不冒、用注册时写的粒子、生物身上的原版效果、玩家身上的原版效果也冒、隐身和信标给的少冒 | sim `mod_effects` 里同名的测试 |
| 别的客户端看得到 | client `others_see_effect_particles` |

## 统一审查第 2 轮（只看第 1 轮的改动和合进来的 main）

一个只读子代理逐条查了第 1 轮的改动：都改对了，合 main 时两边都没丢东西，没有削弱测试。没有非改不可的，六条可改可不改：

| 意见 | 处理 |
| --- | --- |
| 1. 自己有粒子的效果（渗浆、编织……）仍发 512 格 | 记进 `debt.md` |
| 2. 存档里写坏的刻数夹住以后再走几刻，包就不收，云看不见 | 采纳：夹到一半；单元测试 `broken_cloud_ticks_leave_room` |
| 3. 玩家走了，还没结算的药水仍记着他的编号 | 采纳：`Level::forget` 一起清 |
| 4. 刚骑上去的那一刻扔东西速度太大 | 记进 `debt.md` |
| 5. 命令放的爆炸可能错一位 | 原来就有的，记进 `debt.md` |
| 6. `multi-player` 的规格没写从身子里面出发的瓶子穿过去 | 采纳：补规格和场景，测试 `瓶子只放过扔它的人` 已经有 |

采纳的三条里改实现的两条各是一行，没有新的分支。
