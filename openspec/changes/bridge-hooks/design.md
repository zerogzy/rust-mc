# Design

## Context

桥注册方块、物品、生物时用反射看模组的类重写了哪些方法，把重写位交给引擎（`Commit.java`、`Mobs.java`），引擎的回调按位决定进不进 JVM（`block.rs`、`item.rs`、`mob.rs`）。不在名单里的方法只写一句日志。这个变更把名单里引擎已经有回调的那些接上。

下面的表是读代码得来的（main `91d265ca4`）。原版的调用处在 `reference/原版源码-26.3`。

### 方块（引擎：`sim/src/behavior.rs` 的 `BlockBehaviour`）

| Java | 引擎的回调 | 原版 26.3 在哪调 | 怎么办 |
|---|---|---|---|
| `playerWillDestroy` | `player_will_destroy`（`uses.rs` 的 `dig_as`） | `ServerPlayerGameMode.destroyBlock`、`MultiPlayerGameMode.destroyBlock`，`removeBlock` 之前 | 接。门、楼梯、栅栏这些引擎类引擎不调；返回的状态引擎不用 |
| `canSurvive` | `can_survive`（`place.rs` 的 `mod_survives`），引擎类也调 | 放下时，和各个类的 `updateShape` 里 | 接 |
| `canBeReplaced` | `can_be_replaced(state, item, sneaking)` | `BlockPlaceContext` | 接；没有位置、面和点到的地方 |
| `stepOn` | `step_on`（`player.rs`） | `Entity.applyEffectsFromBlocks`，在地上时每刻 | 接；只有玩家，回调里读不到世界 |
| `fallOn` | `fall_on`（`level.rs`），引擎类也调 | `Entity.checkFallDamage`，默认的实现结算摔伤 | 接；只有玩家，摔伤引擎已经按 `fall_damage(state)` 算过 |
| `animateTick` | `animate_tick`、`animates`（客户端 `ambient.rs`） | `ClientLevel.doAnimateTick` | 接；回调里读不到世界 |
| `getSignal`、`getDirectSignal` | 同名（`redstone.rs`） | `SignalGetter` | 接；引擎类引擎不调 |
| `isSignalSource`、`useShapeForLightOcclusion` | 同名，注册时每个状态问一次 | `BlockStateBase` | 接，注册时算好 |
| `entityInside` | `entity_inside.rs`，按 jar 里的标签登记，不说是哪一格 | `Entity.checkInsideBlocks` | 等规划会话定 |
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

**Non-Goals:** 给引擎加回调点；改引擎现有回调的先后。

## Decisions

### D1 重写位重新排

`JavaBlock::overrides()` 把位原样交给引擎，引擎把 1024 认作"重写了 `canSurvive`"、2048 认作"重写了 `fallOn`"，桥却拿 1024 当 `getAnalogOutputSignal`。改成：0～9 位和引擎一致，10 是 `canSurvive`，11 是 `fallOn`，引擎不认识的从 16 位起。`overrides()` 只交 0～11 位。Java 和 Rust 两边的位各写一份，由一个单元测试对着看。

### D2 只读的回调用只读的上下文

`canSurvive`、`canBeReplaced`、`getSignal`、`getDirectSignal` 里 Java 只能读世界，`setBlock` 返回 false 并写一条警告，和现在的 `updateShape` 一样。`stepOn`、`animateTick` 引擎没给世界，里面读方块照现有的规矩报错；这个错按 D3 处理。

### D3 出错

照现有的 `ok`：一个对象的一个方法只写一次日志，这一次按没重写处理。

### D4 按住使用

`Player.startUsingItem(hand)` 问 `getUseDuration`，大于 0 就调引擎的 `start_using`。引擎用满了也调 `release_using`；用了的刻数等于时长时，桥调 `finishUsingItem`，否则调 `releaseUsing`，剩下的刻数是时长减去用了的。用满比原版晚一刻，写进 `debt.md`。

### D5 生物的 `tick` 放在走完以后

引擎的 `tick` 回调在 Goal 之前。模组几乎都写 `super.tick(); 再做事`，后一半在原版里是移动之后才跑的，所以 Java 的 `tick` 放在引擎的 `ai_step` 那一处、Java 的 `aiStep` 之后。写在 `super.tick()` 前面的代码会晚到移动以后才跑，写进 `debt.md`。

### D6 生物的回调只有函数指针

`EntityClass` 收的是 `fn`，带不了数据。照现有的 `ai_step`：函数里按 `kind` 找到 `TypeInfo`。没重写的不登记，引擎那边就是 None。

### D7 注册时问的

`isSignalSource`、`useShapeForLightOcclusion` 每个状态问一次，放进 `registerBlock` 每个状态的那组数里（12 个变 14 个）。`getVoicePitch` 在原型上问，除以原版同一时刻的值得到倍数；`playStepSound` 在原型上调一次，记下它放的声音，一个都没放就是没有声音。

### D8 线程

`animateTick` 在客户端线程上，用客户端那一边的锁；其余都在服务端线程上，客户端预测会先做一遍的（放方块时的 `canSurvive`、`canBeReplaced`）走 `Sides.level()`。生物的回调都拿着那只的锁。不加新的共享静态表。（归档的 bridge-threading D9。）

## Risks / Trade-offs

- 每刻的回调装的模组多了会花时间 → 只在重写了时花；`bench.md` 写每次多少。
- `getSignal` 在红石更新里调得很密 → 同上，单独量一次。
- 别的会话也在改 `sim/src/mob`、`behavior.rs` → 这个变更不改引擎的文件；合并前重新 `merge`。
