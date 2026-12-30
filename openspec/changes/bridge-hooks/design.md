# Design

## Context

桥注册方块、物品、生物时用反射看模组的类重写了哪些方法，把重写位交给引擎（`Commit.java`、`Mobs.java`），引擎的回调按位决定进不进 JVM（`block.rs`、`item.rs`、`mob.rs`）。不在名单里的方法只写一句日志。这个变更把名单里引擎已经有回调的那些接上。

下面的表是读代码得来的（main `91d265ca4`）。原版的调用处在 `reference/原版源码-26.3`。

### 方块（引擎：`sim/src/behavior.rs` 的 `BlockBehaviour`）

| Java | 引擎的回调 | 原版 26.3 在哪调 | 怎么办 |
|---|---|---|---|
| `playerWillDestroy` | `player_will_destroy`（`uses.rs` 的 `dig_as`） | `ServerPlayerGameMode.destroyBlock`、`MultiPlayerGameMode.destroyBlock`，`removeBlock` 之前 | 接，引擎类也调（D9）；返回的状态引擎不用 |
| `canSurvive` | `can_survive`（`place.rs` 的 `mod_survives`），引擎类也调 | 放下时，和各个类的 `updateShape` 里 | 接 |
| `canBeReplaced` | `can_be_replaced(state, item, sneaking)` | `BlockPlaceContext` | 接；没有位置、面和点到的地方 |
| `stepOn` | `step_on`（`player.rs`） | `Entity.applyEffectsFromBlocks`，在地上时每刻 | 接；只有玩家，回调里读不到世界 |
| `fallOn` | `fall_on`（`level.rs`），引擎类也调 | `Entity.checkFallDamage`，默认的实现结算摔伤 | 接；只有玩家，摔伤引擎已经按 `fall_damage(state)` 算过 |
| `animateTick` | `animate_tick`、`animates`（客户端 `ambient.rs`） | `ClientLevel.doAnimateTick` | 接；回调里读不到世界 |
| `getSignal`（连同它问的 `ownSignal`）、`getDirectSignal` | 同名（`redstone.rs`） | `SignalGetter` | 接，引擎类也调（D9） |
| `isSignalSource`、`useShapeForLightOcclusion` | 同名，注册时每个状态问一次 | `BlockStateBase` | 接，注册时算好 |
| `entityInside` | `entity_inside.rs`，原来只能按 jar 里的标签登记，不说是哪一格 | `Entity.checkInsideBlocks` | 接，先扩展引擎的登记（D9） |
| `attack`、`skipRendering` | 没有 | | `debt.md` |

### 物品（引擎：`sim/src/item_behavior.rs` 的 `ItemBehaviour`）

| Java | 引擎的回调 | 原版 26.3 在哪调 | 怎么办 |
|---|---|---|---|
| `getUseDuration` | `ItemUse::start_using(ticks)` | `LivingEntity.startUsingItem` | 接：Java 的 `startUsingItem` 问它，把刻数交给引擎 |
| `onUseTick` | `on_use_tick` | `LivingEntity.updateUsingItem`，减一之前 | 接；不能改方块 |
| `releaseUsing` | `release_using`（松手、用满都调） | `LivingEntity.releaseUsingItem` | 接，见 D4 |
| `getName` | `name` | `ItemStack.getHoverName` | 接翻译键 |
| 其余 14 个 | 没有 | | `debt.md` |

### 生物（引擎：`sim/src/mob/types.rs` 的 `EntityClass`）

| Java | 引擎的回调 | 原版 26.3 在哪调 | 怎么办 |
|---|---|---|---|
| `finalizeSpawn` | `finalize_spawn` | `NaturalSpawner`、`EntityType.spawn` | 接 |
| `mobInteract` | `mob_interact` | `Mob.interact`，拴绳、命名牌之后 | 接；手里的只有名字 |
| `tick` | `ai_step` 的那一处，见 D5 | `ServerLevel.tickNonPassenger` | 接 |
| `customServerAiStep` | 同名 | `Mob.serverAiStep`，Goal 和寻路之后 | 接 |
| `travel` | `travel` | `LivingEntity.aiStep` | 接 |
| `getSoundVolume` | `sound_volume` | 每次出声 | 接 |
| `getVoicePitch`、`playStepSound` | `voice_pitch`、`step_sound`，都是注册时定死的 | 每次出声 | 注册时在原型上问一次 |
| `hurtServer` | 分成三段的回调，不带伤害的数 | 包着 `super` | 不接：一次 Java 调用包不住三段。`debt.md` |
| 其余 8 个 | 没有 | | `debt.md` |

### 事件

| Java | 引擎 | 怎么办 |
|---|---|---|
| `LivingIncomingDamageEvent`、`LivingDamageEvent.Pre` | `hooks/damage.rs` 同名 | 接 |
| 取消 `LivingDeathEvent` | `LivingDeath.cancel`、`set_health` | 接 |
| `receiveCanceled` | `Hooks::fire` 一取消就停 | 只在同一个模组同一档里做到 |
| `RightClickBlock` 只拦方块或只拦物品 | `UseItemOn` 只有整个取消 | `debt.md` |

## Goals / Non-Goals

**Goals:** 表里标"接"的都在原版的那个时候、照原版的意思调到；没重写的不多花时间。

**Non-Goals:** 给引擎加新的回调点（D9 只把已有的几处放宽）；改引擎现有回调的先后。

## Decisions

### D1 重写位重新排

`JavaBlock::overrides()` 把位原样交给引擎，引擎把 1024 认作"重写了 `canSurvive`"、2048 认作"重写了 `fallOn`"，桥却拿 1024 当 `getAnalogOutputSignal`。改成：0～13 位和引擎的 `over` 一致（10 `canSurvive`，11 `fallOn`，12 `playerWillDestroy`，13 给信号的方法），引擎不认识的从 16 位起。`overrides()` 只交 0～13 位。Java 和 Rust 两边的位各写一份，由一个单元测试对着看。

空壳类里 `LanternBlock`、`FaceAttachedHorizontalDirectionalBlock` 有自己的 `canSurvive`，引擎却没有这两个类的行为：模组的子类没重写也要问 Java，不然悬空放得下。Java 另交一位"从引擎没有的原版类继承来的 `canSurvive`"，只有不是引擎类的方块看它。

同样的道理，灯笼、贴着墙的、`RotatedPillarBlock`（连锁链）的子类没重写 `getStateForPlacement` 也用空壳类里照原版写的那份，前两类的 `updateShape`（靠着的没了就掉）也是：引擎按准确的类名派发，不认得它们的子类。

### D2 只读的回调用只读的上下文

`canSurvive`、`canBeReplaced`、`getSignal`、`getDirectSignal` 里 Java 只能读世界，`setBlock` 返回 false 并写一条警告，和现在的 `updateShape` 一样。`stepOn`、`entityInside`、`animateTick` 引擎没给世界：读这一格得到传进来的状态，读别的格子照现有的规矩报错；这个错按 D3 处理。

`stepOn`、`entityInside` 里的实体能受伤（按伤害来源的名字对到引擎的 `Cause`，对不上的算 `generic`）、改速度、出声；位置现问，血量、手里的东西是上一刻的样子；加效果引擎没给路，写进 `debt.md`。生物是一个只有种类和位置的壳。这两个在客户端自己走的一刻里也调，那时算客户端：`level.isClientSide()` 是真，`hurt` 不扣血，和原版一样。

### D3 出错

照现有的 `ok`：一个对象的一个方法只写一次日志，这一次按没重写处理。

### D4 按住使用

`Player.startUsingItem(hand)` 问 `getUseDuration`，负数的不开始，别的调引擎的 `start_using`（0 当 1 刻，不调 `onUseTick`）；吃得下的食物改走引擎的吃，那条路才有结算。引擎用满了也调 `release_using`；用了的刻数等于时长时，桥调 `finishUsingItem`，否则调 `releaseUsing`，剩下的刻数是时长减去用了的。用满比原版晚一刻，写进 `debt.md`。

### D5 生物的 `tick` 放在走完以后

引擎的 `tick` 回调在 Goal 之前。模组几乎都写 `super.tick(); 再做事`，后一半在原版里是移动之后才跑的，所以 Java 的 `tick` 放在引擎的 `ai_step` 那一处、Java 的 `aiStep` 之后。写在 `super.tick()` 前面的代码会晚到移动以后才跑，写进 `debt.md`。

### D6 生物的回调只有函数指针

`EntityClass` 收的是 `fn`，带不了数据。照现有的 `ai_step`：函数里按 `kind` 找到 `TypeInfo`。没重写的不登记，引擎那边就是 None。

`mobInteract` 里引擎不给手里那一叠，只按返回的 `Used` 结算：Java 里对它的改动记下来，变少算用掉一个，换成别的算换掉，磨损算磨损。`finalizeSpawn`、`mobInteract` 里引擎不收命令，对它自己的效果当场改在它身上，别的命令不做、写一次警告。

### D7 注册时问的

`isSignalSource`、`useShapeForLightOcclusion` 每个状态问一次，放进 `registerBlock` 每个状态的那组数里（12 个变 14 个）。`getVoicePitch` 在原型上问，除以原版同一时刻的值得到倍数；`playStepSound` 在原型上调一次，记下它放的声音，一个都没放就是没有声音。

### D8 线程

`animateTick` 在客户端线程上，用客户端那一边的锁；其余都在服务端线程上，客户端预测会先做一遍的（放方块时的 `canSurvive`、`canBeReplaced`）走 `Sides.level()`。生物的回调都拿着那只的锁。不加新的共享静态表。（归档的 bridge-threading D9。）

### D9 引擎现有的几处放宽

规划会话 2026-12-30 定的（甲方案；生物那一段、红石线、`/summon`、喂食是同一天写场景测试时发现、另外问过的）。条件：按标签登记的模组和原来一样，没装模组时不多花时间，引擎的改动单独提交。

- `entity_inside.rs`：`InsideCtx` 多一个 `pos`；`Registrar::entity_inside_block(key, f)` 按方块登记，和按标签的进同一张表，后登记的说了算。没有登记时表还是空的，`run` 照旧第一步就返回。
- 生物原来只在身边有能穿过去的方块（`PASSABLE`）时才跑 `entity_inside`，站着不动时八刻里有七刻整个跳过，碰着栅栏永远轮不到。按方块登记的方块状态带一位新的 `INSIDE`，`collide::collect` 顺手收集；带着它的、站着不动的（先看一个"有没有人按方块登记"的开关）只跑按方块登记的那些，按标签登记的在什么时候调一点不变。
- `place.rs` 的 `wire_connects`：红石线也连有模组行为、状态又是信号源的方块（原版 `BlockBehaviour.shouldRedstoneWireConnectTo` 看的就是 `isSignalSource`）。移植版里 `vanilla_extra` 的讲台、`cc_system_devices` 的电脑也跟着连上，和它们的原版一样。
- `BlockBehaviour::can_be_replaced` 返回 `Option<bool>`：`Some` 说了算，`None` 照原来的规则（原版的重写就是最后的答案）。`kaleidoscope_cookery` 的蒸笼跟着改成 `Some(true)` / `None`，结果不变。
- `entity_inside::run` 对飞着的玩家也跑，蛛网照旧拖不慢飞着的人（原版 `Player.makeStuckInBlock` 飞着时不做），只有旁观的不跑。`kaleidoscope_grilling` 的回调因此飞着也调，和原来的模组一样。
- `stepOn` 用 `on_pos(w, 0.2)` 找脚下那一格（原版 `getOnPosLegacy`），和 `fallOn` 一样。
- 自己写 `travel` 的、没有 AI 的、飞的生物，走完也查按方块登记的那些（原版 `aiStep` 里 `travel` 以后总要查，不看有没有 AI）。
- `InsideEntity` 能问是不是创造模式飞着，`hurt` 返回伤没伤着；`passablefoliage` 照原件不管创造模式飞着的。
- 活板门、台阶的 `updateShape` 不再问能不能待着（原版这两类不问；原版自己的本来就一直能待着）。
- `/summon` 出来的生物，原因是新的 `Why::Command`（原版 `SummonCommand` 给的是 `COMMAND`），`Why::Summoned` 只剩处理器的命令召唤的。
- 右键生物时实体类回调后面的那一半（喂食、驯服、骑……）挪成一个函数，`Interaction::super_mob_interact` 能调它、拿到结果：原版的喂食就在 `Animal.mobInteract` 里，模组调 `super.mobInteract` 要当场喂、看得到结果。调过它、或者说了不要（`skip_engine`）的，引擎不再自己做一遍；桥对没调 `super` 的都说不要。两个都不调的实体类和原来一样。
- `behavior.rs` 的 `over` 加 `PLAYER_WILL_DESTROY`（4096）、`SIGNAL`（8192）。`dig_as` 对标了前者的引擎类也调 `player_will_destroy`；`weak`、`strong` 对标了后者、状态又是信号源的引擎类也问 `get_signal`、`get_direct_signal`。先看状态上的 `SIGNAL_SOURCE`，普通方块不多查表。

不做的另一条路：给 `BlockBehaviour` 加 `entity_inside` 方法。那样每个实体每格都要查行为表，现在的表没人登记时是空的。

## Risks / Trade-offs

- 每刻的回调装的模组多了会花时间 → 只在重写了时花；`bench.md` 写每次多少。
- `getSignal` 在红石更新里调得很密 → 同上，单独量一次。
- 实体穿过方块是热路径，装了带刺的栅栏以后表就不空了 → `bench_hooks` 里量没装、装了但没碰着两种。
- 别的会话也在改 `sim/src/mob`、`behavior.rs` → 引擎的改动只有 D9 那几处，动之前在留言板说；合并前重新 `merge`。
