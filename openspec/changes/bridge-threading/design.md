# Design

## Context

为什么做见 `proposal.md`，现状和证据见 `调研.md`。几条会影响做法的现状：

- 桥是 Rust 的 `crates/jvmbridge` 加 Java 的空壳类。引擎的线程附着进同一个 JVM，进 Java 前拿一把全局锁 `vm::JAVA`，同一条线程可以重入。Java 自己开的线程不碰这把锁。
- Java 能碰的世界是线程局部的栈顶那一项（`context.rs`），只在引擎的回调里有。
- 「现在是谁」按线程记（`people.rs`），改玩家只认正在处理的那个。
- 单人世界的服务端在自己的线程上（`integrated.rs`），专用服务器在主线程上（`dedicated.rs`）。
- `parallel-tick`（2026-12-29 改过的设计）定了：模组的处理器始终在走刻的线程上，一次一个，先后不变；分出去的线程不调处理器。所以**模组看到的服务端线程就是走刻的那条线程**，这个变更不用改它，也不给它加新的串行段。

对照的源码：原版 26.3 的 `BlockableEventLoop`、`ReentrantBlockableEventLoop`、`MinecraftServer`（`waitUntilNextTick`、`shouldRun`、`pollTaskInternal`、`processPacketsAndTick`、`tickServer`、`tickChildren`）、`ServerChunkCache.getChunk`、`Level.getBlockEntity`、`Util`、`Minecraft.runTick`、`RenderSystem`、`PacketProcessor`；NeoForge 26.3.x（`4dfee609`）的 `PayloadRegistrar`、`HandlerThread`、`MainThreadPayloadHandler`、`IPayloadContext`、`SidedThreadGroups`。FML 的 `DeferredWorkQueue`、`EffectiveSide` 不在 `reference/`，看的是 1.21.1 客户端里 `loader-4.0.42.jar` 的字节码；26.3 的版本实现时要再对一次。

## Goals / Non-Goals

**Goals:**

- 照单线程写的模组不改就能跑，结果和原版一致。
- 引擎怎么分线程，模组看不出来。
- 不用模组的世界，不多花时间。

**Non-Goals:**

- 让模组的代码跑得更快。这个变更只保证对；并行见 D10。
- 带 Mixin 的模组。1.21.1 的 141 个 jar 里有 119 个带 Mixin 配置，桥现在整个跳过。线程这一层做好了，它们也还是装不上，要另外排。

## Decisions

### D1 线程有身份

一条引擎线程进 Java 之前说明自己是哪一种：`Role::Server`、`Role::Client`。没说明的算 `Server`，和现在一样。附着时按身份选线程组：`Server` 用 `SidedThreadGroups.SERVER`；`Client` 用主线程组，原版的渲染线程也不在 `SidedThreadGroups` 里，`EffectiveSide` 把不在里面的都算客户端。

已经附着的线程再换身份：先脱开再附着，Java 那边会是一个新的 `Thread` 对象，所以身份在这条线程第一次进 Java 之前说。

`follows(bool)` 现在一个开关管两件事，换成 `Role::Client { beside: bool }`，两件分开：

- **每刻的事件和模组的实体**（`event.rs` 的 `Kind::Tick`、`people::tick` 里的 `leads`、`seat.rs`）：是客户端就不发、不走，不管连的是哪个服务端。现在连着别的进程的服务器时 `follows` 是 false，客户端进程自己也发服务端的每刻事件，原版不会。`LevelTickEvent`、`PlayerTickEvent` 在 NeoForge 的客户端也发，带的是客户端的世界和玩家；桥还没有这两样，发了只会让模组把服务端的事再做一遍，所以先一起不发，记在欠账里。
- **玩家名册**（记住谁在、换世界、重生、有人离开，`people.rs` 和 `event.rs` 的 `bookkeeping`）：看 `beside`。服务端在同一个进程里时以服务端那条线程为准，客户端不动它；连着别的进程时这个进程里没有服务端，名册由客户端自己记，不然预测里的回调找不到玩家对象。

服务端和客户端在同一条线程上时（单人关掉「服务端在自己的线程上」）仍是 `Role::Server`。

`MinecraftServer.getRunningThread()` 是打开世界时服务端线程的 `Thread` 对象。

不选：给 `Thread.currentThread()` 做假。它是 JVM 自带的，改不了；引擎的服务端线程本来就只有一条，真的就够用。

### D2 任务队列在 Java 里，什么时候跑由引擎定

`BlockableEventLoop` 一族照原版的行为写在 Java 空壳里，`MinecraftServer` 和 `Minecraft` 继承它，同时是 `Executor`（netmusic 直接把服务器对象传给 `thenAcceptAsync`）。`TickTask` 和 `shouldRun` 照搬。

引擎的入口是 `Game::run_mod_tasks(w, deadline)`：队列空的时候只看一个原子标志，不进 JVM。调用的地方：

| 在哪 | 什么时候 |
| --- | --- |
| `integrated.rs` 的 `serve` | 等下一刻的循环里，每次醒来一次；暂停时也跑 |
| `dedicated.rs` 的 `run` | 现在一觉睡到下一刻，改成能被叫醒的等待，醒来跑一次 |
| `Game::extra_tick` | 补跑的两刻之间 |
| 客户端每帧，收完包以后、走刻之前；不在世界里时在帧的开头 | 客户端的队列 |

交任务的线程要叫醒在等的那一方：`integrated` 发 `Order::Wake`，`dedicated` 用同样的收信口，由打开世界的一方登记一个叫醒的函数。

`deadline` 照 `runServer`：走完一刻后头一次是「现在加一刻的时长」和「下一刻的点」里晚的那个（`delayedTasksMaxNextTickTimeNanos`），所以服务器再忙，排着的也在这一刻走完就办；办空以后再来的只看下一刻的点。刻速高于 20 或在冲刺时引擎一次补跑几刻，刻与刻之间也照样办一次，冲刺时一刻的时长算 0。

关世界的先后照 `halt`、`runServer` 的 `finally`：先办完这时候排着的（数一下有几件，办的时候新排的不算，免得自己排自己的任务办不完），再算停了，然后存盘、触发 `LevelEvent.Unload`。服务端出错停下时不存盘，也要算停了，不然等着结果的线程永远等下去。客户端断开时照 `Minecraft.disconnect` 丢掉客户端队列里的。

不选：每刻末尾统一跑一次。原版在两刻之间随到随办，后台线程连着交接几次的模组会从几毫秒变成几刻。

### D3 任务里的世界

任务里要能当场读写、改任何一个玩家。`context::Frame` 加一种 `Level`，里面和 `sim::hooks::LevelTick` 一样：`Edits`、`Mobs`、`dyn Players`。它已经是「服务端、所有玩家、当场写」的样子，每刻末尾的处理器在用。

改玩家不走 `Players`：任务交出 (谁, 命令)，这一件办完，`Game::run_mod_tasks` 用现成的 `as_player` 换到他身上执行，和事件里的命令同一条路。读玩家见 D5。

### D4 别的线程碰世界

在 Java 的 `Level` 这一层分：`isSameThread()` 是假时，

- 读方块：交给服务端线程，等结果。原版也是这样（`getChunk` 里 `supplyAsync(...).join()`）。
- 一次拿一整个 16×16×16 的区段，存在这条线程自己手里，这一刻里再读同一区段不用再等；刻数变了就作废，自己写过的格子盖在上面。Mekanism 的挖掘机在自己的线程里读几十万格，一格一等要几分钟。
- `getBlockEntity`：返回 null，和原版一样。
- 写方块、放实体：交给服务端线程，等它办完。原版是拿到区块以后在调用的线程上直接写，会和走刻抢；我们的结果总是原版没抢坏时的那一种。

等的线程不拿 `vm` 的锁，所以服务端线程进得来。

不选：照原版那样在别的线程上直接写。引擎的世界是 `&mut`，没有给它抢的余地。

### D5 改哪个玩家，看对象不看当前

每个玩家对象知道自己是谁、是不是他现在的那一个（`People.Person`）。本地方法收实体编号；已经离开、重生前的对象是 `NO_TARGET`，照旧不作用。

- **改**：正在处理的那个走现在的路，别人的写成 `Cmd::To(编号, 命令)`，放进 `Level::asks`，由 `Game::answer` 换到他身上执行。
- **读**：正在处理的那个现问；别人的读「最近一次的样子」（`Riders::seen`：位置、血量这些数，两只手，模式，潜行，效果）。引擎在换下一个人之前、办每件任务之前更新它：每个人每刻都轮得到，所以最多晚一刻，任务里读到的是现在的。`sim::hooks::Players` 不用来读：事件的回调里没有它，它也没有物品栏，还不给死着的、旁观的。
- **只对正在处理的那个**：换手上的东西、开菜单、坐下。规格没有要求别的人，引擎的这几条路要从他的动作里进。

`sendToPlayer` 的收件人在调用时就写成名字，不再写「正在处理的那个」：模组自己的线程上没有那个人。引擎没说过名字的（测试里直接搭的世界）才照旧。

### D6 每刻事件

引擎加四个事件点，桥把它们对到 NeoForge 的四个事件；`Events.tick()` 里一口气发六个的写法去掉。

| 事件 | 在 `tick_all` 的哪里 |
| --- | --- |
| `ServerTickEvent.Pre` | 开头 |
| `LevelTickEvent.Pre` | `world_part` 之前 |
| `LevelTickEvent.Post` | 方块、生物、掉落物都走完以后 |
| `ServerTickEvent.Post` | 末尾，`self.ticks += 1` 之后 |

世界停着（`tick freeze`）时也发，和原版一样；引擎现有的 `on_level_tick` 停着时不调，不能直接拿来用。

和原版还差一处：原版的玩家在世界之后走（`connection.tick`），我们的在世界之前，所以 `PlayerTickEvent` 在 `LevelTickEvent.Pre` 之前。这是引擎一直以来的先后，改它会动到操作手感，不在这里改。

### D7 网络线程

`executesOn(NETWORK)` 的处理器交给桥自己的线程，两个方向各一条，先后不变。名字照 26.3 单人时的 `Netty Local IO #0`（`EventLoopGroupHolder` 按连接的种类起名，两边一样；专用服务器上原版是 `Netty NIO IO #<几>`，这里不分）；分哪一边看线程组：发往服务端的那条在 `SidedThreadGroups.SERVER` 里（NeoForge 的 `serverEventLoopGroup`），另一条不在。引擎的传输层不变：包还是由走刻的线程收下、解开，再转交。`MAIN` 的照旧。NETWORK 的 `enqueueWork` 进 D2 的队列；`MAIN` 里当场执行，现在就是对的。

### D8 后台线程池用 Java 自己的

`backgroundExecutor()` 换成 `ForkJoinPool`，`ioPool()` 用缓存线程池，个数和名字照 `Util`，优先级也照它：不设。原来写的是低一档，在 Windows 上那是「低于正常」，电脑忙的时候模组的后台任务几秒到一分钟轮不到（对照见 `review.md`）。

不选：接到引擎的 `jobs` 池上。模组的任务会在里面等锁、等网络、等服务端线程（D4），占住几条，编区块和算光照就停了；引擎的线程也要挨个附着进 JVM。分开以后最坏是抢 CPU，不会卡死。

### D9 锁分成两把，另有一条看着的线程

一把锁时，服务端的监听睡半秒，画面就停半秒；服务端 `join` 一个客户端任务会卡死，原版不会。原版里服务端和渲染线程本来就同时跑模组的代码，模组经得起这个，经不起的是桥自己。

所以锁按身份分成两把，前提是桥自己两边都碰的东西先理清：`rmc.bridge` 下的静态表逐个标成「只有服务端碰」「只有客户端碰」「两边都碰，换成并发的」。Rust 一侧的静态量已经各有各的锁，要查的是拿着它们时会不会再进 Java。这一组单独提交，排在最后，不顺可以整组退掉，前面几组不受影响。

看着的线程：有请求等了 5 秒还没人办，就写一条错误，带两条线程的调用栈（`Thread.getStackTrace`）。只写日志，不替模组解开：原版在这种情况下也是卡死。

### D10 并行留到第二阶段，先量再定

第二阶段的问题是：能不能把一部分模组代码从服务端线程挪出去。先不做，理由是代价还不知道，而且照现有的数字多半不急：

| 已经量过的（`compat-bridge-3`、`-4` 的 `bench.md`） | 每次 |
| --- | --- |
| 方块实体每刻，空的 | 约 0.64 µs |
| 方块实体每刻，读写自己 27 格 | 约 1.06 µs |
| 一次事件回调 | 1.2～1.9 µs |
| 一只走桥的生物每刻 | 约 0.6 µs |

照这个推，5000 个会读写自己格子的方块实体一刻约 5 毫秒，是 50 毫秒的一成。这是推算，不是在装满模组的世界里量的，模组自己的逻辑也没算在内。

这个变更加上按模组统计的「一刻里在 Java 花了多久」，并跑一个装满走桥方块实体的场景。第二阶段的门槛：真实的模组组合里，Java 占一刻超过 10 毫秒，才值得做。真要做时，按调用判断，不按模组判断，三条都满足才能挪：

1. 从入口能走到的代码不写静态字段、不碰没有同步的共享集合（字节码静态查；1.21.1 的 141 个 jar 里 129 个有可变的静态字段，多数会在这一条落选）；
2. 跑起来只碰自己那个方块实体和世界的只读部分，写的都记下来最后按原来的次序落实；
3. 同一个世界串行、并行各跑一遍，每刻的改动逐项相同。

任何一条说不准就留在服务端线程上。挪出去以后玩家会不会感觉到先后不同，要用户定，到时候在那个变更里问。

### D11 测试手段

- 线程、队列、跨线程读写：jvmbridge 的场景测试，单独成一个程序，测试模组 `rmc_test_threads`。真的 `game::Game`，走刻的线程和模组的线程都是真线程。
- 等下一刻、暂停、停服：`server` 的场景测试，用真的 `integrated` 和 `dedicated` 主循环。
- 单人世界不重复走刻：客户端的 `--offscreen` 测试视图，默认选项，读日志里的次数。
- 等待用带期限的 `recv_timeout`，不靠睡固定的时间猜先后。

## Risks / Trade-offs

- [锁分开以后，桥里漏标的共享状态会偶尔出错] → 先逐个列表标明再动手，专门的压力场景两条线程同时跑，整组可单独回退。
- [任务把等下一刻的时间用光，收包变慢] → 每跑一个任务看一次时间，超过期限就停，照原版的 `shouldRun`。
- [区段的副本是上一刻的] → 原版在别的线程上读到的也没有保证；自己写过的一定读得到。
- [空壳里没有的类和方法还有很多] → 这个变更只补线程用到的。模组从别的空壳缺口上出错，照旧写明缺什么。
- [`dedicated.rs`、`step.rs` 和 `parallel-tick` 改的是同一处] → 等它合回 main 再开工。
- [FML 的行为看的是 1.21.1 的 jar] → 实现第 5 组之前拿 26.3 的 FML 对一次，对不上先改规格。
