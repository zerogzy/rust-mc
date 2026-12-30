# compat-bridge-threads Specification

## Purpose

走兼容桥的 Java 模组照 Minecraft 的线程规矩运行：看得到一条服务端线程、一条客户端线程、网络线程和后台线程池，任务队列和跨线程读写世界的结果与原版 26.3 一致，不管引擎实际怎么分线程。

## Requirements

### Requirement: 在哪条线程上

照 `MinecraftServer`、`Minecraft`、`RenderSystem`、FML `EffectiveSide`。服务端的回调里 `MinecraftServer.isSameThread()` SHALL 是真、`getRunningThread()` SHALL 就是当前线程、`EffectiveSide.get()` SHALL 是 `SERVER`。客户端线程的回调里 `Minecraft.getInstance().isSameThread()`、`RenderSystem.isOnRenderThread()` SHALL 是真，`EffectiveSide.get()` SHALL 是 `CLIENT`，服务端的 `isSameThread()` SHALL 是假。别的线程上两边的 `isSameThread()` SHALL 都是假，`RenderSystem.assertOnRenderThread()` SHALL 抛 `IllegalStateException`。

#### Scenario: 三种线程各问一遍

- **WHEN** 测试模组在右键方块的监听里、在客户端线程的包处理器里、在自己开的线程里，各问一遍上面几样
- **THEN** 服务端回调答真、假、`SERVER`，客户端线程答假、真、`CLIENT`，自己的线程答假、假，`assertOnRenderThread()` 只在客户端线程上不抛

#### Scenario: 服务端线程不换

- **WHEN** 单人世界和专用服务器各走 100 刻，测试模组每刻记下 `Thread.currentThread()`，第 50 刻起另一个监听也记
- **THEN** 每个世界里记到的都是同一个线程对象，等于 `getRunningThread()`

### Requirement: 服务端的任务队列

照 `BlockableEventLoop`、`MinecraftServer`。在服务端线程上、又不在任务里时，`execute`、`submit` SHALL 当场执行；在任务里或别的线程上 SHALL 排到队尾。队列 SHALL 在两刻之间由服务端线程按先后执行，每个任务只执行一次；等下一刻的时候来了任务 SHALL 马上执行，不等到下一刻。单人世界暂停时 SHALL 照常执行。

#### Scenario: 当场和排队

- **WHEN** 监听里调 `server.execute(A)` 再说一句 `after`，A 说 `a`，A 里再 `server.execute(B)` 又说 `a2`，B 说 `b`
- **THEN** 说的先后是 `a`、`a2`、`after`、`b`，`b` 在这一刻以后、下一刻的每刻事件之前

#### Scenario: 别的线程交来的

- **WHEN** 测试模组的线程依次 `execute` 100 个任务，每个往表里加自己的号
- **THEN** 100 个都在服务端线程上执行，表里是 0 到 99，一个不多不少

#### Scenario: 等下一刻时来的

- **WHEN** 刻速调成每秒 1 刻，一刻走完 100 毫秒以后，测试模组的线程调 `server.submit(...)` 并等结果
- **THEN** 200 毫秒之内等到了，这时世界还没走下一刻

#### Scenario: 暂停着

- **WHEN** 单人世界暂停，测试模组的线程 `submit` 一个任务并等结果
- **THEN** 1 秒之内等到了，`getTickCount()` 没有变

### Requirement: 来不及时任务往后放

照 `MinecraftServer.runServer`、`haveTime`、`shouldRun`。每走完一刻 SHALL 至少留一刻的时长办任务，已经晚了也一样；冲刺（`/tick sprint`）时不留。这段时间用完以后，排进来不到 3 刻的任务 SHALL 留到以后，超过 3 刻的 SHALL 执行。

#### Scenario: 一直忙

- **WHEN** 测试世界每一刻都超时，第 10 刻排进一个任务
- **THEN** 任务在第 10 刻走完、第 11 刻之前执行

#### Scenario: 冲刺着

- **WHEN** 世界在冲刺，第 10 刻排进一个任务
- **THEN** 任务在第 14 刻走完以后执行，前面几刻没有执行

### Requirement: 服务器停了以后交任务

照 `MinecraftServer.scheduleExecutables`、`executeIfPossible`。服务器停了以后，`execute` SHALL 在调用的线程上当场执行；`executeIfPossible` SHALL 抛 `RejectedExecutionException`。关世界时 SHALL 先办完这之前排着的，再算停了，然后才存盘；服务端出错停下的也算停了。

#### Scenario: 停了以后

- **WHEN** 世界关上以后，测试模组的线程调 `execute` 和 `executeIfPossible`
- **THEN** 前一个在这条线程上执行了，后一个抛 `RejectedExecutionException`

#### Scenario: 关之前排着的

- **WHEN** 单人世界里排着 3 个任务时退出世界
- **THEN** 3 个都在服务端线程上执行了，之后才存盘

#### Scenario: 出错停下

- **WHEN** 单人的服务端出错停下，测试模组的线程调 `server.submit(...)` 并等结果
- **THEN** 当场在这条线程上执行，不会一直等

### Requirement: 任务里读写世界

服务端队列里的任务 SHALL 和服务端的回调一样能读写世界、能改在场的任何一个玩家。写下的方块、放进的实体当场读得到。任务抛的异常 SHALL 写进日志，后面的任务和游戏照常。

#### Scenario: 放一块石头

- **WHEN** 测试模组的线程算完以后 `server.execute` 一个任务，任务在一格放石头，马上读这一格，再给记下的玩家加速度效果
- **THEN** 任务里读到的是石头，下一刻世界里那一格是石头，那个玩家身上有速度效果

#### Scenario: 任务抛异常

- **WHEN** 排两个任务，前一个抛 `IllegalStateException`
- **THEN** 日志里有一条错误带着这个异常，后一个照常执行

### Requirement: 客户端的任务队列

照 `Minecraft`。`Minecraft.getInstance().execute`、`submit` 在客户端线程上、又不在任务里时 SHALL 当场执行，别的线程交来的 SHALL 在下一帧开头由客户端线程按先后执行。没有客户端的专用服务器上，碰 `Minecraft` 类 SHALL 和原版一样抛 `NoClassDefFoundError`。

#### Scenario: 服务端线程交给客户端

- **WHEN** 单人世界里，服务端的回调调 `Minecraft.getInstance().execute` 三次
- **THEN** 三个任务都在客户端线程上执行，先后和交的一样，服务端的回调没有等它们

#### Scenario: 专用服务器上没有

- **WHEN** 专用服务器上测试模组调 `Minecraft.getInstance()`
- **THEN** 抛 `NoClassDefFoundError`

### Requirement: 别的线程读写世界

照 `ServerChunkCache.getChunk`、`Level.getBlockEntity`。不在服务端线程上时，`getBlockState`、`getFluidState` 等读方块的 SHALL 由服务端线程在两刻之间办，调用的线程等到结果；`getBlockEntity` SHALL 返回 null；`setBlock`、`addFreshEntity` SHALL 也由服务端线程办完再返回。MUST NOT 抛"不在回调里"的异常，MUST NOT 和走刻的线程同时改世界。

#### Scenario: 后台线程读方块

- **WHEN** 测试模组用 `CompletableFuture.supplyAsync` 在 `Util.backgroundExecutor()` 上读一格金块，世界接着走
- **THEN** 3 刻之内拿到金块，没有异常

#### Scenario: 后台线程问方块实体

- **WHEN** 测试模组的线程对放着方块实体的一格调 `getBlockEntity`，服务端线程的回调也对同一格调一次
- **THEN** 前一个是 null，后一个是那个方块实体

#### Scenario: 边走刻边读写

- **WHEN** 4 条模组线程各在自己的一列上反复放石头、读回来、放空气，共 1000 次，世界同时走刻，玩家在旁边挖方块
- **THEN** 每次读回来的都是自己刚放的，最后各列是空气，玩家挖的那几格是空的

### Requirement: 别的线程大片地读

不在服务端线程上连着读许多格时，MUST NOT 每一格都等服务端线程一次。读到的 SHALL 是这一刻或上一刻世界里的样子；同一条线程自己刚写过的格子，读到的 SHALL 是写进去的。

#### Scenario: 找矿

- **WHEN** 世界照常走刻，测试模组的线程用 `getBlockState` 读 64×64×64 格，里面散着 100 块金块
- **THEN** 100 刻之内读完，数出来的金块是 100

#### Scenario: 一刻里不反复等

- **WHEN** 世界停在同一刻，测试模组的线程读这样的 64×64×64 格，它们分在 100 个区段里
- **THEN** 交给服务端线程办的不超过 200 件，数出来的金块是 100

### Requirement: 互相等住要说出来

服务端线程在模组的回调里停了 5 秒以上，同时有别的线程在等它办事时，日志里 SHALL 有一条错误，写明在等的线程名、它要办的事和两条线程当时的调用栈；同一次等待只写一条。

#### Scenario: 回调里等后台线程

- **WHEN** 监听里交给后台线程读一格方块，用 `get(8, SECONDS)` 等它
- **THEN** 日志里有一条这样的错误，带着后台线程的名字和监听的类名；8 秒后监听收到 `TimeoutException`，世界接着走刻

### Requirement: 两条线程不互相挡

服务端线程在模组的回调里时，客户端线程进出模组的代码 MUST NOT 等它，反过来也一样，除非模组自己在等。

#### Scenario: 服务端回调很慢

- **WHEN** 服务端的一个监听睡 500 毫秒，客户端线程在这期间调 20 次走桥的客户端处理器
- **THEN** 20 次在监听醒来之前都做完了

#### Scenario: 服务端等客户端

- **WHEN** 服务端的监听调 `Minecraft.getInstance().submit(...)` 并 `join()`
- **THEN** 客户端线程下一帧办完，监听拿到结果，两条线程都接着走

### Requirement: 后台线程池

照 `Util`。`Util.backgroundExecutor()` SHALL 是名字为 `Worker-Main-` 加编号的守护线程，个数是处理器数减 1，至少 1、最多 255；`Util.ioPool()` SHALL 是名字为 `IO-Worker-` 加编号的守护线程，按需要增加。模组任务占满后台线程池时，游戏自己的后台活（编区块、算光照）SHALL 照常做。

#### Scenario: 名字和个数

- **WHEN** 处理器数为 N 的机器上，测试模组往 `backgroundExecutor()` 交 4N 个各睡 100 毫秒的任务，往 `ioPool()` 交 1 个
- **THEN** 前者见到的不同线程不超过 max(N-1, 1) 条，名字都以 `Worker-Main-` 开头，后者的以 `IO-Worker-` 开头，都是守护线程

#### Scenario: 占满了

- **WHEN** 测试模组用不返回的任务占满 `backgroundExecutor()`，玩家走进没生成过的地方
- **THEN** 新的列照常生成出来，玩家脚下有方块
