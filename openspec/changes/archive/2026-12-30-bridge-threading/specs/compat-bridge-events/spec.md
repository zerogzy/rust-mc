# Spec Delta

## MODIFIED Requirements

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
