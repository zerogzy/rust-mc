# compat-bridge-events Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 监听事件和读配置：三种登记写法、引擎事件对到哪些 NeoForge 事件、启动阶段的先后、取消和出错怎么处理、`ModConfigSpec` 怎么对到引擎的模组配置。

## Requirements

### Requirement: 登记监听的写法

jar 的 Java 代码用 `addListener`、`register` 加 `@SubscribeEvent`、`@EventBusSubscriber` 登记的监听 SHALL 在对应的引擎事件触发时被调到。`addListener` 没给事件类时 SHALL 从 lambda、方法引用或匿名类认出来。同一个事件 SHALL 按优先级从 `HIGHEST` 到 `LOWEST` 调，同一档按登记的先后。

#### Scenario: 三种写法都收到

- **WHEN** 测试模组用 lambda、方法引用、匿名类、`register(对象)`、`register(类)`、`@EventBusSubscriber` 各监听一次破坏方块事件，玩家挖掉一块石头
- **THEN** 六个监听各被调一次，拿到的位置和方块是这一格的

#### Scenario: 按优先级调

- **WHEN** 测试模组按 `LOWEST`、`NORMAL`、`HIGHEST` 的先后登记三个破坏方块的监听，玩家挖掉一块石头
- **THEN** 调用顺序是 `HIGHEST`、`NORMAL`、`LOWEST`

#### Scenario: 登记错了报错

- **WHEN** 测试模组对一个没有 `@SubscribeEvent` 方法的对象调 `register`
- **THEN** 抛 `IllegalArgumentException`，模组接住以后其余监听照常

### Requirement: 事件对到引擎

NeoForge 的事件 SHALL 照 design.md D2 的表对到引擎的事件，字段的值和引擎事件里的一致。Java 里取消、改挖掘速度、改能不能捡、改掉落表 SHALL 在引擎里起作用，后面优先级的监听 SHALL 看到改过的值；取消以后后面的监听 SHALL 不再被调。

#### Scenario: 取消破坏

- **WHEN** 测试模组在 `NORMAL` 取消对金块的 `BreakBlockEvent`，另有一个 `LOW` 的监听，玩家挖金块
- **THEN** 金块还在，`LOW` 的监听没有被调

#### Scenario: 取消放置

- **WHEN** 测试模组取消放下钻石块的 `BlockEvent.EntityPlaceEvent`，玩家放一个钻石块
- **THEN** 那一格还是空气

#### Scenario: 点击方块和物品

- **WHEN** 玩家左键一个方块、右键一个方块、对空使用手里的木棍
- **THEN** `LeftClickBlock`、`RightClickBlock`、`RightClickItem` 的监听各被调一次，位置、面、手和手里的物品对得上（引擎的左键事件没有面，`LeftClickBlock.getFace()` 是 `null`）

#### Scenario: 点生物和打生物

- **WHEN** 玩家右键一只猪、再左键打它
- **THEN** `EntityInteract` 和 `AttackEntityEvent` 的监听各被调一次，目标的种类是 `minecraft:pig`；监听取消了攻击时猪不掉血

#### Scenario: 改挖掘速度

- **WHEN** 测试模组把石头的挖掘速度乘 2
- **THEN** 引擎事件的新速度是原来的 2 倍，更低优先级的监听读到的新速度也是 2 倍

#### Scenario: 改方块掉落

- **WHEN** 测试模组在 `BlockDropsEvent` 里给泥土的掉落加一个钻石
- **THEN** 挖掉泥土掉出泥土和钻石各一个

#### Scenario: 捡起和丢出

- **WHEN** 测试模组不许捡圆石、取消丢出木棍
- **THEN** 捡起事件的结果是不能捡，丢出事件被取消；捡别的东西时 `ItemEntityPickupEvent.Post` 的监听被调，原来的数量对得上

#### Scenario: 受伤、死亡、重生

- **WHEN** 玩家受 3 点伤，之后死亡、重生
- **THEN** `LivingDamageEvent.Post`、`LivingDeathEvent`、`PlayerEvent.Clone` 的监听依次各被调一次，伤害是 3，`isWasDeath` 是真

#### Scenario: 生物受伤

- **WHEN** 一只猪受 3 点伤，没有死
- **THEN** `LivingDamageEvent.Post` 的监听被调一次，`getEntity()` 的种类是 `minecraft:pig`，扣掉的血和原来的伤害都是 3

#### Scenario: 世界打开、保存、关闭

- **WHEN** 触发世界的打开、保存、关闭
- **THEN** `LevelEvent.Load`、`LevelEvent.Save`、`LevelEvent.Unload` 的监听依次各被调一次

#### Scenario: 事件里读写世界

- **WHEN** 测试模组在右键绿宝石块的监听里把它上面一格换成玻璃，接着读这一格
- **THEN** 读到的是玻璃，事件做完以后世界里那一格是玻璃

### Requirement: 引擎没有的事件

监听引擎没有对应的事件 SHALL 不影响模组装载，SHALL 写一条含模组 id 和事件类名的警告，同一个模组的同一个事件类只写一次。没有任何监听的引擎事件 SHALL 不进 JVM。

#### Scenario: 没有对应的事件

- **WHEN** 测试模组在同一个类里用 `@SubscribeEvent` 监听 `BreakBlockEvent` 和引擎没有的 `ServerChatEvent`
- **THEN** 模组装上了，日志里有一条警告含 `rmc_test_events` 和 `ServerChatEvent`，破坏方块的监听照常被调

#### Scenario: 没人监听的不进 JVM

- **WHEN** 只装物品的测试模组，它没有监听破坏方块，玩家挖掉一块石头
- **THEN** 挖的前后 `jvmbridge::upcalls()` 不变

### Requirement: 监听出错

监听抛异常 SHALL 不让游戏退出：写一条含模组 id、事件类名和异常类名的错误，同一个监听只写一次，同一档后面的监听照常被调。

#### Scenario: 监听抛异常

- **WHEN** 测试模组监听挖铁块并抛 `IllegalStateException`，后面还有一个监听，玩家挖两个铁块
- **THEN** 两个铁块都挖掉了，后面的监听被调两次，日志里只有一条含 `rmc_test_events`、`BreakBlockEvent`、`IllegalStateException` 的错误

### Requirement: 启动阶段的事件

配置加载完以后 SHALL 在模组事件总线上依次触发 `RegisterPayloadHandlersEvent`、`ModConfigEvent.Loading`、`FMLCommonSetupEvent`、`FMLClientSetupEvent`、`FMLLoadCompleteEvent`，每个模组的每个事件一次（`ModConfigEvent.Loading` 每个配置一次）；`enqueueWork` 的任务 SHALL 在这个事件的全部模组的监听都跑完以后、下一个事件之前，按交的先后执行（照 FML `DeferredWorkQueue`），一个任务抛异常不影响后面的。这时注册的内容和配置的值 SHALL 都读得到。

#### Scenario: 顺序和次数

- **WHEN** 测试模组监听这几个事件并记下先后，走完启动、加载配置
- **THEN** 日志里的先后是上面的顺序，各一次，`FMLCommonSetupEvent` 里读到的配置值是文件里的值

#### Scenario: 两个模组的任务

- **WHEN** 两个测试模组在 `FMLCommonSetupEvent` 里各说一句，再用 `enqueueWork` 各排一个任务，前一个模组的任务抛异常
- **THEN** 先是两个模组各说一句，然后是两个任务，后一个任务照常执行，都在 `FMLClientSetupEvent` 之前

### Requirement: 每刻和延后执行

服务端、世界、玩家的每刻事件 SHALL 每个游戏刻各触发一次 `Pre` 和一次 `Post`，玩家死着时、一个玩家都不在时也触发服务端和世界的。`ServerTickEvent.Pre` SHALL 在这一刻别的事之前，`LevelTickEvent.Pre` 在世界走之前，`LevelTickEvent.Post` 在方块和生物都走完以后，`ServerTickEvent.Post` 在最后；同一个事件 SHALL 先给完全部模组再触发下一个。服务端线程回调 Java 时当前线程的 `ThreadGroup` SHALL 是 `SidedThreadGroups.SERVER`，客户端线程的 SHALL 不是。延后执行的代码拿着重生以前的玩家时，对它的改动 SHALL 不作用到重生以后的玩家身上。

#### Scenario: 每刻一次

- **WHEN** 世界走 5 刻
- **THEN** `ServerTickEvent.Post` 的监听被调 5 次，`getServer().getTickCount()` 每次加 1

#### Scenario: 延后执行

- **WHEN** 测试模组照 MCreator 的 `queueServerWork` 写法（先看线程组），在右键红石块时排一个 10 刻以后给玩家加速度效果的任务
- **THEN** 第 9 刻玩家身上没有速度，第 11 刻之前有了

#### Scenario: 重生以后不作用

- **WHEN** 排了任务以后玩家死亡并重生，再走 20 刻
- **THEN** 重生以后的玩家身上没有速度

#### Scenario: 世界走之前和之后

- **WHEN** 场上有一个每刻把自己上面一格换一次的走桥方块实体，两个测试模组在四个服务端、世界的每刻事件里都记下那一格是什么，走 1 刻
- **THEN** 记下的先后是 `ServerTickEvent.Pre`、`LevelTickEvent.Pre`、`LevelTickEvent.Post`、`ServerTickEvent.Post`，每个事件两个模组挨着；两个 `Pre` 看到的是换之前的，两个 `Post` 看到的是换之后的

#### Scenario: 没人在场

- **WHEN** 专用服务器把 `pause-when-empty-seconds` 设成 0，没有玩家，走 5 刻
- **THEN** 服务端、世界的 `Pre`、`Post` 各 5 次，玩家的每刻事件 0 次

### Requirement: 配置

`ModContainer.registerConfig` 登记的 `ModConfigSpec` SHALL 对到 `mod-config`：文件名、注释、默认值、范围、列表、枚举照 NeoForge 的写法写进配置目录，读到的值交给 Java 的 `ConfigValue.get()`。文件里不合格的值（含 Java 校验函数不认的）SHALL 改正。加载以前调 `get()` SHALL 抛 `IllegalStateException`。`STARTUP` 类型 SHALL 写一条警告，值是默认值。

#### Scenario: 生成默认文件

- **WHEN** 配置目录是空的，测试模组登记了 `LOCAL` 配置，含分类 `general`、布尔、有范围的整数、双精度、字符串、枚举、字符串列表
- **THEN** 目录里有 `rmc_test_events-local.toml`，每一项的注释、范围和默认值齐全

#### Scenario: 读到文件里的值

- **WHEN** 文件里写好了和默认值不同的合格的值
- **THEN** Java 里每一项 `get()` 是文件里的值

#### Scenario: 改正不合格的值

- **WHEN** 文件里整数超出范围、列表里有一个 Java 校验函数不认的元素
- **THEN** 整数变成范围内最近的值，列表去掉那个元素，文件被改正，有一份备份

#### Scenario: 加载以前读

- **WHEN** 测试模组在构造函数里调 `get()`
- **THEN** 抛 `IllegalStateException`，模组接住以后照常装上
