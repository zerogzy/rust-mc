# Design

## Context

- 第一步的设计在 `openspec/changes/archive/2026-12-25-compat-bridge/design.md`，下面写"旧 Dn"的指它。旧 D1（只有编号过边界）、旧 D9（线程局部的上下文栈、出错只写一次日志）继续有效。
- 引擎这边现成的：`Registrar::on::<E>`（`crates/sim/src/hooks`）、`ItemBehaviour`（`item_behavior.rs`、`item_use.rs`）、`Cmd`、`ConfigBuilder`（`hooks/config.rs`）。处理器只读世界、交命令，不直接改。
- NeoForge 26.3 的事件类在 `reference/NeoForge-26.3`。总线（`net.neoforged.bus`）和 FML 不在参考源码里，行为照 bus 8.0.5、loader 4.0.45 的字节码；`ModConfig.Type` 在 26.3 是 `CLIENT`、`LOCAL`、`SYNCED`、`STARTUP`（参考源码里的用法）。
- 试点 Spooky Foods：14 个 `Item` 子类重写 `finishUsingItem`，先 `super` 再调过程类；岩浆曲奇用 `queueServerWork(80, …)`，它先看当前线程的 `ThreadGroup` 是不是 `SidedThreadGroups.SERVER`，再由 `ServerTickEvent.Post` 的监听数刻数。

## Goals / Non-Goals

**Goals:** 第三波 `compat-bridge-2` 小节的四条；没有 Java 监听的事件、没重写方法的物品不进 JVM。

**Non-Goals:** 带 Mixin 的 jar；Java 写的渲染器、界面、实体；联机（网络包只收下登记，不收发）；往别的注册表（效果、粒子……）注册；配置热加载和 Java 里改配置写回文件。欠的逐条记 `debt.md`。

## Decisions

### D1 总线

`net.rmc.Bus` 换掉 `QuietBus`。每个模组一个模组事件总线，全局一个 `NeoForge.EVENT_BUS`。一条监听记：事件类、优先级、是哪个模组登记的、怎么调。登记时的检查和报错照 bus 8.0.5：`register(对象)` 只认非静态的 `@SubscribeEvent` 方法、`register(类)` 只认静态的，反了、一个都没有、方法参数不是恰好一个 `Event`、事件类是抽象的，都抛 `IllegalArgumentException`。

`addListener(Consumer)` 没给事件类时要自己认。原件读 lambda 的常量池；桥用一个私有的探针事件调一次 `accept`：lambda 的代理在进模组代码之前先把参数转成它要的类型，转不了抛 `ClassCastException`，从里面取出类名。不抛的（写成 `Consumer<Event>`）按认不出处理，抛 `IllegalStateException`，和原件一样。

`receiveCanceled` 收下但不起作用：引擎里事件一被取消就不再往下传。

`@EventBusSubscriber`：`select` 挑候选类时连它一起找，模组构造完以后把 `modid` 对得上（没写算本模组）的类登记上：静态的 `@SubscribeEvent` 方法，参数是 `IModBusEvent` 的进模组总线，别的进游戏总线。单机按客户端算，`value` 里没有 `CLIENT` 的跳过。一个类装不上（引用了桥里没有的客户端类）写一条错误、跳过这个类，模组照常。

### D2 对到引擎的事件

| 引擎 | NeoForge |
|---|---|
| `PlayerTick` | `ServerTickEvent.Pre`、`LevelTickEvent.Pre`、`PlayerTickEvent.Pre`、`PlayerTickEvent.Post`、`LevelTickEvent.Post`、`ServerTickEvent.Post`，按这个顺序 |
| `BreakBlock` | `BreakBlockEvent` |
| `BlockDrops` | `BlockDropsEvent` |
| `PlaceBlock` | `BlockEvent.EntityPlaceEvent` |
| `LeftClickBlock`、`UseItemOn`、`UseItem`、`EntityInteract` | `PlayerInteractEvent` 的 `LeftClickBlock`、`RightClickBlock`、`RightClickItem`、`EntityInteract` |
| `AttackEntity` | `AttackEntityEvent` |
| `BreakSpeed` | `PlayerEvent.BreakSpeed` |
| `PlayerClone` | `PlayerEvent.Clone` |
| `LivingDamagePost`、`LivingDeath` | `LivingDamageEvent.Post`、`LivingDeathEvent` |
| `ItemEntityPickupPre`、`ItemEntityPickupPost`、`ItemToss` | `ItemEntityPickupEvent.Pre`、`ItemEntityPickupEvent.Post`、`ItemTossEvent` |
| `LevelLoad`、`LevelSave`、`LevelUnload` | `LevelEvent.Load`、`LevelEvent.Save`、`LevelEvent.Unload` |

优先级 `HIGHEST`…`LOWEST` 对 `Prio::First`…`Last`。`register::init` 问 Java 这个模组在哪些（事件，优先级）上有监听，只订阅这些；每次触发调 `Callbacks.event(模组, 事件, 优先级, …)`，现建一个 Java 事件对象、依次给这一档的监听。能改的值放在引擎的事件里：回调完把取消、新速度、能不能捡、掉落表读回来，下一档看到的是改过的。原件里同一次触发是同一个对象，这里不是，模组拿对象当键的写法不行。

每刻的六个是例外：不管监听是哪一档，每个模组只订阅一次 `PlayerTick`（`Prio::Normal`），一次进 JVM 按上面的顺序触发六个、每个再按五档给监听。分五档各订一次的话，`Post` 的 `HIGHEST` 会跑到 `Pre` 的 `NORMAL` 前面。代价是几个模组之间按模组先后，不按优先级。

引擎事件里没有的东西：`LeftClickBlock` 是哪一面（给 `null`）、放置前的方块和点的是哪个方块（没有 `getBlockSnapshot`、`getPlacedAgainst`）、方块掉的经验、`LivingDamageEvent.Post` 里格挡掉的伤害（算 0）、点生物时点在哪（给零向量）。右键方块引擎两只手只触发一次，都算主手。只不许方块或只不许物品（`setUseBlock`、`setUseItem` 只设一个）做不到，写一次警告；两个都不许算取消。取消死亡写一次警告、不起作用。`mod-entity-ai` 合进来以后，受伤事件生物也发、带原来的伤害，桥照着接；它新加的 `LivingIncomingDamage`、`LivingDamagePre` 和能取消的死亡这次不接。

引擎的事件在玩家死着、睡着时也每刻触发 `PlayerTick`，所以服务端每刻事件不会停。`MinecraftServer.getTickCount()` 是这个事件带的刻数。

注册做完以后（启动阶段的事件里）才登记的监听：这个模组在这一档已经订阅过的照样收到，没有的写一条警告。

### D3 引擎没有的事件

桥里没有的事件类，加载模组类时要有东西顶上，不然整个监听类都反射不了。`Loader` 找不到 `net.neoforged.` 下名字以 `Event` 结尾或含 `Event$` 的类时，用 JDK 的 `java.lang.classfile` 现造一个空的 `Event` 子类。登记到表外的事件类时写一条警告，含模组 id 和事件类名，每个模组每个事件类一次；监听不会被调到。

### D4 启动阶段的事件和配置

配置全读完以后引擎会调 `Registrar::on_config_dir` 登记的函数（`mod-config`）。桥在里面做一次、对全部走桥的模组：先把配置值交给 Java，再逐个阶段触发 `ModConfigEvent.Loading`（每个配置一次）、`FMLCommonSetupEvent`、`FMLClientSetupEvent`、`FMLLoadCompleteEvent`；`enqueueWork` 当场执行。`RegisterPayloadHandlersEvent` 在 `FMLCommonSetupEvent` 之前触发一次，登记的网络包收下，登记了就写一条"还没有对应的功能"的警告。

`ModConfigSpec.Builder` 的 Java 这边只记声明。注册时逐项交给引擎的 `ConfigBuilder`：布尔、整数、长整数、双精度、字符串、这些的列表、限定取值、枚举。带校验函数的（`define(…, Predicate)`、`defineList`）由引擎在检查时回调 Java。引擎要加两样：`define_checked`（带校验函数）和 `define_names`（按名字的枚举，`define_enum` 的取值要写死在 Rust 里，用不了）。

`CLIENT`、`LOCAL`、`SYNCED` 对 `ConfigType` 同名的；`STARTUP` 引擎没有，写警告、一直是默认值。加载前 `ConfigValue.get()` 照原件抛 `IllegalStateException`；`getDefault()` 随时能用。`set` 只改内存，`save` 写一条警告。

### D5 上下文

上下文栈（旧 D9）加三种：

- 用物品：`BlockCtx` 加 `ItemUse`。能读写世界；手上这一叠是 `ItemUse` 的。
- 吃完：`FinishUse`。能交命令、改手上这一叠、取世界的随机数；读不了方块（引擎在这里借不出世界），读写方块抛 `IllegalStateException`，按出错处理。
- 事件：`Ctx` 加事件里的玩家（可能没有）。能读世界、交命令。`setBlock` 变成 `Cmd::SetBlock`，标志位不看；同一次回调里再读这一格读到新的。

方块回调里交命令走新加的 `BlockCtx::cmd`（放进 `lv.events`，这一刻里执行）。只读的两种（`updateShape`、`getStateForPlacement`）照旧不做、写一次警告。

### D6 玩家和生物的壳

`Player` 不再是一个常量：重生（`PlayerClone`）和进世界（`LevelLoad`）时换一个新对象，旧的作废，对它的改动什么也不做。延后执行的闭包拿着旧玩家时就不会作用到新玩家身上（原件里旧实体已经移除）。桥为此总是订阅这两个事件；有 Java 模组时才装，别的时候没有开销。

生物：事件里的目标是一份快照（编号、种类、位置、血量），`addEffect`、`removeEffect`、`discard` 按编号交命令。`EntityType.spawn` 交 `Cmd::SpawnMob`，返回一个还没有编号的壳，对它的改动（朝向）不起作用。

### D7 物品

`Commit` 用反射看 `Item` 子类重写了哪几个方法，得出位表交给引擎。位表不是 0 才带 `JavaItem`（实现 `ItemBehaviour`）。`Consumable` 带吃完的效果（`onConsume`）时，没重写 `finishUsingItem` 也算重写，因为效果在 Java 里做。引擎不会调的方法（`inventoryTick`、`hurtEnemy`、`mineBlock`、`releaseUsing`、`onUseTick`、`isFoil` 等）重写了就在启动时写一条日志。

- `finishUsingItem`：回调里的 `ItemStack` 连着 `FinishUse` 手上的那一叠。`super.finishUsingItem` 调 `FinishUse::consume`（默认结算和减 1 个），再做 `Consumable` 的效果。返回的不是这一叠时，换成返回的。抛异常时：默认结算没做过就补做，做过就不再做，已经交出的命令照样执行。
- `use`：`super.use` 是 `ItemUse::start_consuming`。`InteractionResult.Success.heldItemTransformedTo` 对 `transform_to`。
- `useOn`、`interactLivingEntity`：照 `ItemBehaviour` 的约定。出错按没重写处理。
- `appendHoverText`：不在世界的回调里，只给文字；`Component` 的翻译键、参数和颜色带过来，别的样式不带。

食物：`FoodProperties` 存的是算好的饱和，引擎要系数，除回去以后取乘回来正好相等的那个 `float`。没有食物、只有 `Consumable` 的当成营养 0、随时能吃。`ItemUseAnimation.DRINK` 对新加的 `ItemProps::drink`（喝的声音，没有碎屑）；自定义的声音不带。

### D8 命令

| Java | 引擎 |
|---|---|
| `LivingEntity.addEffect`、`removeEffect` | 玩家 `Cmd::AddEffect`、`RemoveEffect`；生物 `AddMobEffect`、`RemoveMobEffect` |
| `Entity.igniteForSeconds`、`igniteForTicks` | `Cmd::Fire`（按秒，不满一秒进一），再 `Cmd::Freeze(0)`（原件点燃会清冻结） |
| `Entity.setTicksFrozen` | `Cmd::Freeze` |
| `Entity.hurt`、`hurtServer`（玩家） | `Cmd::Damage` |
| `Level.explode` | `Cmd::Explode` |
| `Level.addParticle`、`ServerLevel.sendParticles` | `Cmd::add_particle`、`Cmd::send_particles` |
| `EntityType.spawn` | `Cmd::SpawnMob` |
| `Player.sendSystemMessage`、`sendOverlayMessage` | `Cmd::Message` |
| `Player.addItem`、`Inventory.placeItemBackInInventory` | `Cmd::Give` |

引擎没有的效果、生物名字写一条警告、不做。

### D9 线程

跑 sim 的线程附着到 JVM 时，线程组给 `SidedThreadGroups.SERVER`。建 JVM 的线程本来在 `main` 组，建好以后先脱离，再带着组重新附着（JNI 允许建 JVM 的线程脱离）。

### D10 `Math.random()`

jar 里的 `Math.random()` 就是 JDK 的随机数，照原样。手工移植版换成了世界的确定随机数，所以对照概率时两边各跑很多次，比"出现过的结果"这个集合和频率，不比单次。

### D11 测试

- 测试模组：`testmod/rmc_test_events`（监听、配置、启动阶段）、`testmod/rmc_test_items`（食物、使用、命令）。监听收到事件时用 log4j 的 `Logger` 写一行 `@@ …`，Rust 从 `world::log::Capture` 看（世界打开、启动阶段这类事件没有玩家，发不了消息）。
- `tests/scenario_compat_bridge_events.rs`、`tests/scenario_compat_bridge_items.rs`：CI 和本机都跑。公共部分放 `tests/common/mod.rs`。
- `tests/jar_compat_bridge_foods.rs`：要 Spooky Foods 的 jar，进本机清单。写法照 `jar_compat_bridge.rs`：同一段脚本在两个子进程里各跑一次，一个装移植版、一个走桥，逐行比。
- 配置写到 `rmc-test-` 临时目录。

## Risks / Trade-offs

- [探针认事件类靠异常的文字] → 只取自己的探针类引起的那一个；认不出就报错，不猜。单元场景覆盖 lambda、方法引用、匿名类三种。
- [每刻进一次 JVM] → 只有模组监听了每刻事件时才有；`bench.md` 记一次回调的时间。
- [`--mods` 的改动让带 `--mods` 的截图多装 jar] → 平常启动（不带 `--mods`）不变；要和以前一样就加 `--no-java`。

## 性能和内存

热路径是每刻事件和挖掘速度。没有监听时引擎只多一次 `hooks.has` 判断（本来就有）。有监听时一次触发一次 JNI 调用、一个事件对象，都在新生代。
