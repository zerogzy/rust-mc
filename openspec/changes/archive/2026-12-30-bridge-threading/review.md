# 自查和审查记录

## 变异检查

做法：把一处判断去掉，跑 `scenario_compat_bridge_players`（第 3 组起加上 `scenario_compat_bridge_threads`），要有测试失败，再改回来。

- **客户端先做一遍时不该做的 16 处**：第一轮 9 处有测试发现，7 处没有（邻居变了、随机刻、计划刻、挖掉的事件、掉落的事件、下来、开菜单）。补了三个测试，再跑一遍，7 处都发现了。
- **第 3 组 5 处**：对别人的命令不写是谁、换人时不记样子、读别人当成读现在这个人、收件人不写名字，4 处有测试发现。世界走完以后再记一次全部玩家的样子，去掉了没有测试失败：每个人每刻换人时都记过，这一次是多余的，删了，design.md D5 跟着改。

## 第 4 组：读方块要不要拿整个区段（4.2）

场景「找矿」：模组自己的线程读 64×64×64 格，世界照 50 毫秒一刻走。debug 编译，各跑一次。

| | 刻 | 耗时 |
| --- | --- | --- |
| 一格一等 | 77 | 3.89 秒 |
| 一次拿一个区段 | 2 | 0.10 秒 |

这张表也说明原来的测试守不住要守的事：一格一等用了 77 刻，「100 刻之内」照样通过；拿整个区段的那版，别的 worktree 在编译时反而用了 151～618 刻。50 毫秒一刻时，刻数量的是机器忙不忙。改成（规划会话同意）：

- 同一个测试，金块 100 和 100 刻不变，世界每办 40 件走一刻，不看钟。
- 新加「一刻里不反复等」：世界停着，同样的格子最多等 200 次。
- 实际用的时间不再有测试看着，记在 `bench.md`。

变异检查，在 CI 的机器上，闲着、忙着（每个核另开 3 个占满 CPU 的进程）各 3 轮：

| | 办 40 件走一刻 | 世界停着 | 原来的测试 |
| --- | --- | --- | --- |
| 不改 | 145～146 次、3 刻，都过 | 114 次，都过 | 闲 1～2 刻，忙 74～98 刻，都过 |
| 一格一等 | 262144 次、6553 刻；忙时 60 秒没数完。都不过 | 262144 次；忙时没数完。都不过 | 闲 696～738 刻，忙时没数完，都不过 |
| 只留 1 个区段 | 21005 次、525 刻；忙时没数完。都不过 | 20480 次；忙时没数完。都不过 | 闲 53～56 刻，过；忙时没数完，不过 |

所以原来的测试在慢的机器上拦得住一格一等，在本机（77 刻）拦不住；只留 1 个区段的，机器闲着时都拦不住。

## 第 4 组：后台线程池的优先级（D8）

「后台线程读方块」要 3 刻之内读到，别的 worktree 在编译时有一次用了 47 刻。对照：测试程序和 4 个占 CPU 的进程（普通优先级）一起钉在两个核上，各跑 6 次。

| 线程池的优先级 | 通过 | 用了几刻 |
| --- | --- | --- |
| 低一档（4，Windows 的「低于正常」） | 0/6 | 153～371，另外 3 次 60 秒也没读到 |
| 不设，和原版一样 | 6/6 | 3 刻以内 |

26.3 的 `Util.makeExecutor`、`makeIoExecutor` 都不设优先级，只有服务端线程（8）和游戏线程（10）在处理器多于 4 个时调高；NeoForge 也没有设。改成不设。

## 第 4 组：查出的别的问题

区段只看刻数和改动的次数作废，换了世界、刻数正好一样时，同一条线程读到的是上一个世界。打开世界时也算一次改动；测试 `a_new_world_drops_the_old_sections` 改之前失败。

第 4 组的变异检查，7 处：区段过一刻作废、改过作废、换世界作废、自己写的那一格换掉、世界关了放开、错误只写一条，6 处有测试发现。去掉「别的线程问方块实体得到 null」的没有：测试里那条线程先问，桥手里还没有这个方块实体，本来就是 null。改成服务端线程先问，再做一遍，`a_mod_thread_gets_no_block_entity` 失败，7 处都有测试守着。

## 第 5 组：FML 的版本（5.1）

NeoForge 26.3（`4dfee609`）的 `gradle.properties` 写的是 FML 12.0.17。从 `maven.neoforged.net` 下载 `loader-12.0.17.jar`（SHA-1 `839a0248253c0799f3816070abf5e2949383b45a`，和官方给的一致；放在项目外，不进仓库），和设计时看的 1.21.1 的 4.0.42 逐条比字节码：`DeferredWorkQueue`、`EffectiveSide`、`SidedThreadGroup`、`ParallelDispatchEvent` 只有编译器起的 lambda 名字不同，做的事一样。规格不用改。

## 第 5 组的变异检查

第一轮 25 处，17 处有测试发现，8 处没有：网络线程交的任务、启动阶段排的任务算在谁头上，补跑的刻的 `ServerPre`、`LevelPre`，冻结着的刻的 `LevelPre`，打开世界时刻数清零，没人听的事件不进 JVM，监听的优先级。都补了测试。对照意见改的那些另做一轮，和这 8 处一起验。

## 第 6 组的变异检查（6.3）

在 CI 上跑整个 `jvmbridge` 的测试，一次改一处。分锁以后各边一份的：

| 去掉什么 | 有没有测试失败 |
| --- | --- |
| 画生物时服务端正在碰它，不等 | `a_busy_mob_is_drawn_as_it_was` |
| 客户端有自己的菜单 | `the_client_has_its_own_menu` |
| 客户端预测里改了方块实体，不写回引擎 | 原来没有，补 `a_predicted_change_to_a_block_entity_is_not_written_back` |
| 两把锁（退回一把） | `a_slow_server_callback_does_not_hold_up_the_client` 等 3 个失败，还有几个卡住，跑不完 |
| 服务端正在建的生物，客户端不等 | 原来没有，补 `a_mob_being_built_is_not_drawn_yet` |
| 画的时候渲染器读服务端的世界，当场报错、不等 | 原来没有，补 `a_renderer_reading_the_world_does_not_wait_for_the_server` |

网络包和每刻事件的 12 处也重跑了一遍，11 处有测试失败。「客户端晚到的回话不进下一次的世界」没有，补了 `a_late_client_reply_stays_out_of_the_next_world`。

这个测试在没有变异的代码上也失败，查出一个真的错：人走没走，要到那一边下一次回调时才知道，那时下一次的世界可能已经开了，回话就发给了它的服务端。改成客户端也看收到包时开着的是哪一次的世界（`23c54ba11`）。

教训：头两遍跑 s5、s6 时都写着「有测试失败」，失败的是不相干的测试（没有变异也失败的，和机器慢了用 4 刻的 `a_background_thread_reads_a_block`）。看变异的结果要看失败的是不是守着那一处的测试，并且它在没有变异时是过的。

## 静态量哪边碰（6.1）

客户端线程进 Java 的入口：右键和放方块的预测（`use`、`placement`、`placedBy`、`updateShape`、`itemInteract`）、物品提示、菜单和界面、画模型、发往客户端的包、客户端的任务。别的都只有服务端线程进。启动时写好、之后只读的不用管：两条线程都在那以后才起。

| 静态量 | 哪边碰 | 处理 |
| --- | --- | --- |
| `People` 的 `ALL`、`person`、`current` | 两边 | 各边一份 |
| `Menus` 的 `menu`、`title`、`pos`、`shown`、`screen`、`counter`、`moving`、`OTHERS` | 两边 | 各边一份，客户端另造菜单 |
| `BlockEntities` 的 `CACHE`、`TOUCHED`、`depth`、`limit` | 两边：预测里 `getBlockEntity`、`setBlock` | 各边一份 |
| `BlockEntities.FAILED` | 两边 | 并发的 |
| `Callbacks.using` | 两边 | 各边一份 |
| `Entities.ALL` | 两边：预测里 `getEntitiesOfClass`、`addFreshEntity` | 并发的；走刻、清掉只有服务端 |
| `Entities.next` | 任何线程，造实体就取 | `AtomicInteger` |
| `Ids` 的 `bindings`、`states` | 两边 | 已经是 `volatile` 加 `synchronized` |
| `Ids` 的 `ITEMS`、`ITEM_IDS` | 两边，头一次用到时写 | 已经加锁 |
| `Ids.SHAPES` | 两边，头一次用到时写 | 已经加锁：只在 `synchronized` 的 `shape()` 里碰 |
| `Ids.SHELLS` | 只在 `make` 里，它是 `synchronized` | 不用 |
| `Mobs` 的 `DEFS`、`BY_TYPE`、`pending` | 启动时写 | 不用 |
| `Mobs` 的 `COPIES`、`NEXT` | 两边 | 表已经是并发的；里面的 `Mob` 对象服务端在改、`Renders.frame` 在读，每只一把锁，客户端拿不到就用上一次的样子 |
| `ModConfigSpec.testing`、`Mobs.pendingMod` | 启动时 | 不用 |
| `Renders.SLOTS` | 引擎来要模型 | 已经加锁 |
| `Renders` 的 `LAYERS`、`BUILT`、`PROVIDERS` | 启动时写，客户端建模型时读 | 已经加锁 |
| `Renders` 的 `NEW_LAYERS`、`NEW_RENDERERS` | 启动时 | 不用 |
| `Events` 的 `WANTED`、`SEALED`、`WARNED` | 任何线程登记监听 | 已经加锁 |
| `ModLoading` 的 `CURRENT` | 每条线程一个 | 不用 |
| `ModLoading` 的 `pending`、`READY`、`CONTENT`、`MODS` | 启动时 | 不用 |
| `Payloads` 的 `KINDS`、`BY_NAME`、`done` | 启动时写，之后只读 | 不用 |
| `BiomeModifiers`、`Far`、`Threads` | 任何线程 | 已经是并发的或每条线程一个 |
| `MenuScreens.SCREENS` | 启动时写 | 不用 |

Rust 一侧：`people.rs` 的 `PEOPLE` 两边碰，没办的事（换人、走人、重生、换世界）和 `java` 各边一份，名册共用。`HERE`、`STACK`、`OPS`、`GFX`、`CONSUMED` 每条线程一个。`menu.rs` 的 `OPEN` 两边碰，只为写日志，改成带在菜单上。`context.rs` 的 `LAST_TICK`、`ticks.rs` 的 `COUNT` 只有服务端写。`KEYS`、`KINDS`、`MODS`、`READERS`、`TYPES` 启动时写。各处的 `SAID` 是只写一次的日志，自己有锁。拿着这些锁时会不会再进 Java，在 6.3 里逐处看。

逐处看的结果（6.3）：

- 拿着再进 Java 的只有 `mob.rs` 的 `Handle.saved`（建副本时一直拿着，免得建出两个）。客户端画的时候改成试一下，服务端正在建就这一帧不画。
- 找类、找方法的 `OnceLock` 也在里面进 Java，但进之前先拿自己那一边的锁，另一边等它时它不用等另一边，不会互相等。
- 反过来还有一处：客户端画生物时拿着这只的锁，模组的渲染器这时读 `ServerLevel` 的话会去等服务端，服务端可能正等这把锁。所以客户端画生物、造副本的时候不等服务端，和分锁以前一样报错（`Side.sharing`）。

## 任务队列的对照（2.5）

只读子代理拿 26.3 的 `BlockableEventLoop`、`MinecraftServer`、`IntegratedServer`、`Minecraft` 和 NeoForge 的补丁对照，提了 11 条看得出的出入。

| 出入 | 处理 |
| --- | --- |
| 走完一刻以后的时限漏了「至少留一刻的时长」，服务器一直忙时任务要等 3 刻 | 改。规格的「一直忙」写错了，照原版改正，另加「冲刺着」 |
| 关世界时还排着的任务丢了 | 改：先办完这时候排着的 |
| 存完盘才算停了 | 改：存盘之前就算 |
| 服务端出错停下时不算停，等结果的线程永远等下去 | 改 |
| `submit` 的任务抛异常不写日志，`submitAsync` 不是公开的 | 改，照 NeoForge |
| 补跑的两刻之间不办任务 | 改 |
| 客户端断开时不丢掉排着的；收包之前就办任务；`Minecraft.getRunningThread` 不公开 | 改 |
| 没有 `TaskScheduler` | 补 |
| 换世界以后还是同一个 `MinecraftServer` 对象 | 记欠账 |
| 任务里抛 `Error` 时原版让游戏崩溃，桥只写日志 | 记欠账 |
| 在回调里用 `managedBlock` 办的任务，看到的是那次回调的世界 | 记欠账 |

## 每刻事件和网络包的对照（5.5）

只读子代理对照 `PayloadRegistrar`、`NetworkRegistry`、`MainThreadPayloadHandler`、`IPayloadContext`、`MinecraftServer.tickServer`、`tickChildren`，提了 17 条。

| 出入 | 处理 |
| --- | --- |
| 各个每刻事件里问的 `getGameTime` 不一样，读档以后差得更多 | 改：都用世界自己的刻数 |
| 世界关了以后，上一次的处理器还能把任务交进下一次的世界，排着的包也还处理 | 改：交任务抛 `RejectedExecutionException`，包丢掉 |
| 人走了，还排着的包照样处理 | 改：丢掉 |
| `context.player()` 是收到时的对象，重生以后是旧的 | 改：现问 |
| 用 `context.handle` 转交没登记过的包时抛异常 | 改成写日志；原版还会断开，桥做不到 |
| 登记的阶段过了还能登记 | 改：抛 `UnsupportedOperationException` |
| 「正在跑哪个模组的代码」所有线程共用一个 | 改成每条线程一个，网络线程上也记 |
| 模组的生物跟着玩家的每刻事件走，不在世界的一刻里 | 记欠账 |
| 补跑的刻没有 `PlayerTickEvent`；地形没到时也没有 | 记欠账 |
| 玩家的 `Pre`、`Post` 挨着发，中间没有东西 | 记欠账 |
| `hasTime()` 总是 true | 记欠账 |
| 自动存盘在 `ServerTickEvent.Post` 以后 | 记欠账 |
| 暂停时不处理包 | 记欠账 |
| 单人时包在 `ServerTickEvent.Pre` 以后处理 | 记欠账 |
| 网络线程交的任务和主线程的包，先后可能和原版不同 | 记欠账 |
| 发往客户端的包没有处理器时不拦启动 | 早就这么定的，记欠账 |
| 一个方向一条网络线程，所有玩家共用 | 记欠账 |

## 统一审查（7.2，2026-12-30）

主代理自己看（冲刺期间不开审查子代理），看的是从提案提交到 `dabbb4e62` 的改动：两把锁和各边一份的那些、任务队列和引擎里调它的地方、别的线程读写世界、生物的副本和画图、网络包。没有要改实现的意见。分锁时的错由测试和变异检查查出，在这之前已经改了（见上面几节）。

看到了、不改的：

| 情况 | 为什么不改 |
| --- | --- |
| 进 Java 一直失败、任务又没出队时，`run_some_tasks` 会一直重试 | 到得了 Rust 的错都在任务出队以后抛，没找到能触发的办法 |
| 别的线程正要交一件读写时世界关了又开：排进去和看停没停之间正好夹着「丢掉上一次的任务、又开了」，那条线程会一直等；晚一点排进去的会在新的世界里办 | 要这条线程正好停在两行代码中间，并且那段时间里关掉、又打开了一个世界；要改的话照 `Payloads.Context` 记着是哪一次的世界 |

## 端到端和真 jar（7.1、7.4，2026-12-30）

用 CI 编的 `eb49e4479`，真的客户端，走真实输入。之后分支又合了一次 main（village-blocks），这几项没有重跑。

| 核对什么 | 结果 |
| --- | --- |
| 每刻的事件，单人（`tools/compat/ticks.ps1`） | 40 刻，`server.post` 每刻正好一次、都在服务端线程组里，两次之间 `server.pre`、`level.pre`、`level.post` 各一次 |
| 每刻的事件，专用服务器 | 服务器进程 40 刻，同上；客户端进程 0 次 |
| 右键时模组看到哪一边，单人 | 客户端 `Render thread`、`CLIENT`；服务端 `Server thread`、`SERVER`；模组自己开的线程跟着开它的那一边，在两边的线程上都不算 |
| 同上，专用服务器 | 客户端进程同单人。服务器进程那一行没有：测试模组在那里读 `RenderSystem`，专用服务器上没有这个类（`NoClassDefFoundError`，NeoForge 上也一样）。服务端的线程由上面每刻事件的那一条核对 |
| 17 个真 jar 装在一起开世界，和 main（`03cd15488`）比日志 | 去掉数字和耗时以后没有只在一边出现的行。两边都是装上 12 个 Java 模组，MouseTweaks、AppleSkin、Carry On 不装 |
| `ls_spooky_foods` 的延后任务 | 吃一块岩浆曲奇，抗火在开始按右键以后约 6.1 秒看到，main 也是 6.1 秒（吃 32 刻加延后 80 刻是 5.6 秒，约 0.3 秒问一次）。只加了一次 |

日志里另有一条错误：单人和专用服务器的客户端上，测试模组的 `meter` 把世界直接转成 `ServerLevel`，客户端先做一遍时转不了。是测试模组写得不对，桥照常往下走。

## 全量测试（7.3，2026-12-30）

提交 `2750a8d37`（合上了 main `688330abb`：village-blocks、附魔、药水）。CI 运行 52680443171 的 release、test 都过；本机那一半 209 条全过。

前面几次：`eb49e4479`、`06900497e` 的 CI 都全过；`8e7d45fb7` 的本机那一半败过一条 `scenario_appleskin::icons_from_jar`，是这个 worktree 的 `run/mods/` 里没放 AppleSkin 的 jar，放上以后在 `350c3d407` 上 209 条全过。
