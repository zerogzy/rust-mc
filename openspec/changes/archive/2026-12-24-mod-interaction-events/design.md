# Design

## Context

模组接口的事件总线在 `crates/sim/src/hooks/mod.rs`：`trait Event`、`Registrar::on::<E>(优先级, 处理器)`、只读的 `Ctx`（读方块、时间、附件，交命令）、`enum Cmd`。现在有 13 个事件，都是方块、物品、生物生成和掉落、玩家每刻、世界加载保存这几类。命令有换方块、拆方块、掉物品、给物品、扣血、着火、加效果、提示、改附件。

缺的是玩家和生物打交道的那一半，以及"把一格连同里面的东西拿走再放回去"。本变更是三天冲刺 sim 线的第 2 段（`docs/冲刺.md`），内容取自 Carry On 2.12.4（NeoForge 26.3）逻辑部分实际用到的东西。只补接口，用测试模组验证；Carry On 的逻辑不迁，`crates/sim/src/haul.rs` 和 `crates/client/src/interact.rs` 里写死的搬运原样留着。

Carry On 的事实是从 jar 的字节码读出来的（`javap`，只读不执行）：订阅 `RightClickBlock`、`EntityInteract`、`BreakSpeed`、`BreakBlockEvent`、`AttackEntityEvent`、`LivingIncomingDamageEvent`（只读）、`LivingDeathEvent`（只读）、`PlayerEvent.Clone`、`PlayerLoggedOutEvent`、`ServerTickEvent.Post`；搬起用 `removeBlockEntity` 加 `removeBlock(pos, false)`，放下用 `getStateForPlacement`、`setBlockAndUpdate`、`BlockEntity.loadStatic`；缓慢用 `MobEffectInstance(SLOWNESS, 100000000, 等级, false, false)`，放下时 `removeEffect`；声音音量 1.0、音高 0.5；按键消息 `carryon:key_pressed` 是客户端发给服务端的。

对照过的 NeoForge 26.3（`reference/NeoForge-26.3`，`src/main/java/net/neoforged/neoforge/event/` 和 `patches/net/minecraft/`）：

- `PlayerInteractEvent.EntityInteract`：能取消，字段 `target`、`location`，取消时默认返回 `PASS`；在 `Player.interactOn` 开头由 `CommonHooks.onInteractEntity` 触发。
- `AttackEntityEvent`：能取消，字段 `target`；在 `Player.attack` 开头由 `CommonHooks.onPlayerAttackTarget` 触发。原版 `MultiPlayerGameMode.attack` 在 `player.attack` 之后调 `resetAttackStrengthTicker`，取消了冷却也重置。
- `PlayerEvent.BreakSpeed`：能取消，字段 `state`、`originalSpeed`、`newSpeed`（能改）、`pos`；`EventHooks.getBreakSpeed` 取消时返回 -1。原版 `BlockBehaviour.getDestroyProgress` 对硬度 -1 的方块直接返回 0、不调 `Player.getDestroySpeed`，硬度 0 的照样调。
- `LivingIncomingDamageEvent`（能取消、能改数值）、`LivingDamageEvent.Pre` 和 `.Post`（`Post` 不能取消，带 `newDamage`）。
- `LivingDeathEvent`：能取消，字段 `source`；在 `LivingEntity.die`、`Player.die`、`ServerPlayer.die` 开头触发。
- `PlayerEvent.Clone`：不能取消，字段 `original`、`wasDeath`；在 `ServerPlayer.restoreFrom` 里触发。
- `ItemEntityPickupEvent` 是抽象类，下面有 `Pre`（`TriState canPickup`，默认 `DEFAULT`，不能取消）和 `Post`（`originalStack`、`currentStack`）。`ItemEntity.playerTouch` 的补丁：`Pre` 的结果是 `FALSE` 就返回；是 `TRUE`，或者延迟到了并且目标对，才 `inventory.add`，放进去了触发 `Post`。
- `ItemTossEvent`：能取消。`CommonHooks.onPlayerTossEvent` 先建好掉落物再发事件，取消就返回 `null`：掉落物不进世界，物品也不还。
- `PayloadRegistrar.playToServer(type, codec, handler)`、`ClientPacketDistributor.sendToServer(payload)`。

对照过的原版 26.3（`reference/原版源码-26.3/net/minecraft`）：`Level.getBlockEntity`、`Level.removeBlockEntity`、`Level.removeBlock(pos, movedByPiston)`（换成 `fluidState.createLegacyBlock()`）、`LevelWriter.setBlockAndUpdate`、`BlockEntity.loadStatic`、`BlockEntity.saveWithId`、`LivingEntity.addEffect`、`removeEffect`、`swing`、`Level.playSound`、`Entity.remove(RemovalReason)`、`ServerLevel.addFreshEntity`。

引擎这边查到的现状（main `de98bc8`）：

- 事件触发有三条路：`Edits::fire`（sim，方块编辑里）、`Mobs::fire`（sim，生物更新里，上下文不带附件和方块实体表）、`crate::hooks::fire`（client，经 `Level::fire`，上下文带 `Level::sources` 给的世界附件、玩家附件、方块实体表）。
- 命令最后都由 client 的 `hooks::apply` 分两类执行：`Cmd::for_player()` 的改玩家和物品栏，其余交给 `Edits::run`。
- `Player::hurt(cause, damage)`（`crates/sim/src/vitals.rs`）是玩家受伤的唯一入口，sim 和 client 里很多地方直接调，它手里没有事件总线和世界。
- 效果存成（效果，刻，等级）三项，没有"无粒子、无图标"。
- `sim::level::BlockEntity` 能 `Clone`、能按内容比较；`sim::mob::Mob` 能 `Clone`，不能比较。存档里方块实体的打包在 `crates/client/src/save.rs`，依赖只有 client 才有的数据。
- 写死的搬运：`interact.rs` 的 `start_use` 开头，搬着东西就走 `put` 并返回；潜行、空手、没骑东西而且 `lift` 成功也返回。这两步都在右键方块事件之前。

## Goals / Non-Goals

**Goals:**

- 补 9 个事件：右键实体、攻击实体、挖掘速度、玩家受伤以后、死亡、玩家重生、捡起物品前、捡起物品后、丢出物品。名字、字段、取消和修改的语义照 NeoForge 26.3。
- 处理器能读方块实体；能用命令把一格整个拿走、把一格连同方块实体摆回去；能去掉效果、放声音、让玩家挥手；能把生物拿走、放回。
- 客户端到服务端的消息：注册、发送、下一刻送达。
- 不装订阅这些事件、不交这些命令的模组时，行为逐项不变。
- 存档格式不动。

**Non-Goals（没做的，收尾时逐条抄进 `debt.md`）：**

1. 把 Carry On 的逻辑迁成模组。迁的时候除了下面几条，还缺：
   - 物品栏的几处拦截（原模组用 Mixin 锁住快捷栏）：切快捷栏（`guns::select`）、丢物品和换手（`main.rs` 的丢弃键、换手键）、开物品栏、中键选取、捡到的物品落进当前格。对应 NeoForge 的 `PlayerSwitchHotbarSlotEvent` 和几处 Mixin。
   - 界面打开事件（原模组在 `ScreenEvent.Init.Post` 里把界面关掉）、`PlayerContainerEvent`。
   - `/carryon` 命令（要先有命令接口）。
   - 配置和黑名单（方块、实体的标签和配置文件）。
   - 旧存档里搬着的东西（`inv.carry`，存档里的 `CarryData`）转成模组附件。
   - 搬着时变慢现在是 `Player.burden`、`Player.hold` 两个字段，要改成缓慢效果。
   - `PlayerLoggedOutEvent`、`ServerTickEvent.Post`。
2. 受伤之前的事件（`LivingIncomingDamageEvent`、`LivingDamageEvent.Pre`）：取消伤害、改数值。见 D6。
3. 生物受伤的事件。受伤事件这次只对玩家。
4. 死亡事件的取消（NeoForge 里能取消，取消后不死）。
5. 右键实体事件按主手、副手各触发一次，`location`（点在实体身上的位置），`setCancellationResult`（取消时指定返回值）。
6. `Mobs` 里的生物以外的实体：掉落物、船、矿车、盔甲架、别的玩家。右键、攻击它们不触发这两个事件。
7. 处理器里查"这样放会放成什么状态、能不能放"（`getStateForPlacement`、`canSurvive`、`mayPlace`）。见 D9。
8. 效果的"无粒子、无图标"开关（`MobEffectInstance` 的 `visible`、`showIcon`），给生物加、去效果。
9. 方块实体、生物快照的可序列化形式（`saveWithId`、`Entity.save`）。快照只在内存里传，不能放进随存档的附件，退出世界就没了。
10. 生物那一侧触发的事件（生物生成、生物掉落、生物的死亡）里读方块实体和附件。
11. 放声音命令的类别（`SoundSource`）和"不放给某个玩家"（`except`）。
12. 捡起事件里掉落物自己的数据（年龄、主人、目标）；漏斗、生物捡东西不触发。
13. 丢出事件只接了丢弃键和界面里拖到外面这几处；别的把物品从玩家身上丢进世界的路径（死亡掉落、给物品放不下掉在脚下）没有逐条对 NeoForge，这次不触发。
14. 服务端到客户端的消息（`playToClient`）、配置阶段的消息、消息的编解码（`StreamCodec`）、真的走网络。
15. 性能验收（逐组跑分、测波动），只在收尾对照一次。
16. 统一审查里没采纳的意见。

## Decisions

### D1 事件定义放在现有的总线上

9 个事件都是 `sim::hooks` 里的类型，实现现有的 `trait Event`，订阅还是 `Registrar::on::<E>(优先级, 处理器)`。Rust 类型名照 NeoForge 的类名，字段名照它的 getter 去掉 `get`、改成蛇形：

| 类型 | NeoForge | 字段 | 能取消 |
|---|---|---|---|
| `EntityInteract` | `PlayerInteractEvent.EntityInteract` | `actor`、`target: &Mob` | 能 |
| `AttackEntity` | `AttackEntityEvent` | `actor`、`target: &Mob` | 能 |
| `BreakSpeed` | `PlayerEvent.BreakSpeed` | `actor`、`state`、`pos`、`original_speed`、`new_speed`（能改） | 能 |
| `LivingDamagePost` | `LivingDamageEvent.Post` | `actor`、`source: Cause`、`new_damage` | 不能 |
| `LivingDeath` | `LivingDeathEvent` | `entity`（玩家或 `&Mob`）、`source`（玩家：`Cause`；生物：是不是玩家杀的） | 这次不能 |
| `PlayerClone` | `PlayerEvent.Clone` | `actor`（新玩家）、`original_pos`、`original`（旧附件，只读）、`was_death` | 不能 |
| `ItemEntityPickupPre` | `ItemEntityPickupEvent.Pre` | `actor`、`stack`、`can_pickup: TriState`（能改） | 不能 |
| `ItemEntityPickupPost` | `ItemEntityPickupEvent.Post` | `actor`、`original_stack`、`current_stack` | 不能 |
| `ItemToss` | `ItemTossEvent` | `actor`、`stack` | 能 |

`TriState` 是新的三值枚举（`True`、`Default`、`False`），照 `net.neoforged.neoforge.common.util.TriState`。

`Hooks` 里每个事件加一张处理器表（和现有的 13 张一样），`freeze` 的排序、`has::<E>()` 都要带上新的。新事件的类型定义放新文件 `crates/sim/src/hooks/interaction.rs`，`hooks/mod.rs` 里只加字段、`impl Event` 用的访问函数和再导出。

每个触发点先看 `hooks.has::<E>()`，没人订阅就不建事件、不走总线，这是"行为不变"和不变慢的保证。

### D2 每个事件在哪一侧触发

照 `mod-event-bus` 归档 design.md D7 的思路：动作的判定在哪一侧，事件就在哪一侧触发；client 触发的经 `crate::hooks::fire`，交出的命令照现有规则在这一刻里由 `hooks::drain` 执行。

| 事件 | 哪一侧 | 位置 | 说明 |
|---|---|---|---|
| `EntityInteract` | client | `interact.rs` 的 `start_use` 里，`self.touch(...)`（生物对右键的反应）之前 | 排在写死的搬运和右键方块事件之后（见 D13）。取消就跳过 `touch`，接着往下走 `use_thing` |
| `AttackEntity` | client | `interact.rs` 的 `start_attack` 里，`self.strike(...)` 之前 | 取消就不调 `strike` 里结算伤害的那一段；冷却重置和挥手照常（见 D4） |
| `BreakSpeed` | client | `interact.rs` 的 `destroy_progress` 里，速度算完、除以硬度之前 | 这个函数现在拿不到 `lv` 和 `w`，要从 `continue_destroy` 传进来。硬度小于 0 的在这之前就返回了 |
| `LivingDamagePost` | client | `hooks.rs` 的新函数，每刻在 `player_tick` 旁边调 | `Player::hurt` 只记账，见 D6 |
| `LivingDeath`（生物） | sim | `crates/sim/src/mob/mod.rs` 里触发 `MobDrops` 的那一处之前 | 经 `Mobs::fire`，上下文不带附件和方块实体表（Non-Goals 第 10 条） |
| `LivingDeath`（玩家） | client | 同 `LivingDamagePost` 的那个函数，分发完这一刻的受伤记录以后 | 玩家从活着变成死了的那一次，见 D6 |
| `PlayerClone` | client | `camera.rs` 的 `respawn` 记下旧位置和旧附件，下一刻在同一个函数里触发 | `respawn` 手里没有世界，见 D6 |
| `ItemEntityPickupPre`、`Post` | client | `entities.rs` 玩家碰掉落物的那一段循环 | 见 D7 |
| `ItemToss` | client | `main.rs` 里调 `fx.world.throw(...)` 的三处（丢弃键、`Out::Throw`、界面的 `Action::Throw`） | 三处合成一个辅助函数，放 `hooks.rs`，见 D7 |

### D3 事件里的生物是只读引用

`EntityInteract`、`AttackEntity`、`LivingDeath` 里的生物是 `&Mob`：处理器直接读种类、位置、血量、是不是幼年、编号（`Mob.id`）。要留着以后放回去的，`clone` 一份。不另外做"按编号查生物"的上下文方法：处理器拿到的总是事件里的这一只。

`Mob` 的字段是引擎内部的形状，不是 NeoForge 的 `Entity` 接口。兼容桥要的那一层以后在它上面包，这次不做。

### D4 右键实体、攻击实体的取消

- `EntityInteract` 取消：不调 `touch`，照"没点到实体"往下走，手里的物品照常可以对空用（`UseItem` 照常触发）。照 NeoForge：取消时 `interactOn` 返回 `cancellationResult`，默认 `PASS`，客户端接着走 `useItem`。
- `AttackEntity` 取消：伤害、击退、武器耐久都不发生。冷却照样重置、挥手照常：`strike` 里 `self.strength = 0` 和挥手事件要挪到判断取消之后仍然执行的位置。实施时注意 `strike` 现在是先结算再清冷却，别把顺序改了（没人订阅时一个字节的行为都不能变）。
- 两个事件主手、副手只触发一次，和现行的右键方块事件一样（Non-Goals 第 5 条）。

### D5 挖掘速度

`destroy_progress` 现在是：硬度小于 0 返回 0；硬度是 0 返回 1；否则速度 = 工具速度 × 效果倍率，水下、离地各除以 5，再除以硬度和 30 或 100。

改成：硬度小于 0 照旧返回 0（不触发）；速度照旧算出来以后，生存模式并且有人订阅时触发 `BreakSpeed`，`original_speed` 是算出来的值；取消返回 0（原版是负数，效果一样：进度不涨）；否则用 `new_speed` 接着算。硬度是 0 的方块也要先算速度、触发事件，取消了返回 0，没取消返回 1。没人订阅时硬度 0 的分支和现在一样直接返回 1，不多算。

创造模式的瞬间破坏不走 `destroy_progress`，不触发。

### D6 受伤、死亡、重生：玩家身上记账，每刻分发

`Player::hurt` 有几十个调用方，分在 sim 和 client，手里都没有事件总线。在它里面触发事件要把总线和世界一路传进去，改不动；所以能取消、能改数值的"受伤之前"这次不做（Non-Goals 第 2 条），只做"受伤以后"：

- `Player` 加一张只在内存里的表 `hurts: Vec<(Cause, f32)>`（不存档，不进 `Clone` 以外的任何比较）。`hurt` 里真的扣了血（`left > 0`）就记一条（原因，扣掉的血量）。表有上限（比如 32 条），满了丢最早的，防止没人取时一直涨。
- client 每刻在 `hooks.rs` 的新函数里（调用点紧挨着 `camera.rs` 里的 `crate::hooks::player_tick`）：把表取走；有人订阅 `LivingDamagePost` 就按先后各触发一次。
- 同一个函数里判断玩家死亡：上一刻活着、这一刻不活着，触发一次 `LivingDeath`，死因是刚取走的表里最后一条的原因；表是空的（直接把血量改成 0 的路径）用 `Cause::Magic`。"上一刻活着"记在 client 这边，不加进存档；进世界时按当时的状态初始化，读进一个已经死了的存档不触发。
- 重生：`camera.rs` 的 `respawn` 手里没有世界，没法当场触发。它在筛附件（`on_death`）之前把旧位置和没筛过的旧附件留一份在内存里；下一刻同一个函数发现有这份东西，触发 `PlayerClone`，然后丢掉。处理器用现有的 `Cmd::SetData` 把要留的数据写到新玩家身上。
- 这个函数里的先后：受伤 → 死亡 → 重生，然后才是现有的玩家每刻事件。

这样受伤事件最迟晚一刻（这一刻里在分发之后才受的伤，下一刻才发），规格里写的就是"最迟在下一刻结束之前"。

`modtest::Game` 的 `tick` 里要照同样的先后调这个分发（测试辅助和 client 共用 sim 里的一个函数最好，避免两份逻辑）。

### D7 捡起、丢出

捡起（`entities.rs` 玩家碰掉落物的循环）现在的条件是：延迟到了、物品栏放得进去。改成：

1. 玩家活着、碰到了，并且有人订阅 `ItemEntityPickupPre`：触发，`can_pickup` 一开始是 `Default`。
2. `False`：这一刻跳过这个掉落物。`True`：不看延迟。`Default`：照旧看延迟。
3. 照旧往物品栏放（背包自动收纳那一步 `backpack::work::pickup` 也照旧）。放进去至少 1 个并且有人订阅 `ItemEntityPickupPost`：触发，带捡之前的那叠和地上剩下的那叠。

延迟没到时也触发 `Pre`（NeoForge 就是这样），所以一个掉落物在玩家脚下时每刻触发一次；没人订阅时不触发，循环和现在一样。

丢出：三处 `fx.world.throw(&player, stack)` 换成一个辅助函数：有人订阅就触发 `ItemToss`，取消了不调 `throw`（物品已经从物品栏拿走，就没了，照 NeoForge）；没取消或没人订阅照旧 `throw`。

### D8 读方块实体

`Ctx` 加 `block_entity(pos) -> Option<&BlockEntity>`，读现有的 `Sources.entities`（`Level::sources` 已经给了）。只读，读到的是 `sim::level::BlockEntity`：`items`、`data`、`total`、`sign`、`title`、`attachments` 这些字段。要带走的 `clone` 一份包进 `Arc`。

`Mobs::fire` 那一路不带 `Sources`，读到 `None`（Non-Goals 第 10 条）。第 1 段给模组方块加的方块实体类型用的是同一个结构，一样读得到。

### D9 两条方块命令

- `Cmd::RemoveBlock(pos)`：照 `removeBlockEntity` 加 `removeBlock(pos, false)`。执行时复用 `Edits::lift`（`haul.rs`）去掉 `movable` 判断以后的那一段：先从 `lv.entities` 拿掉方块实体（连带解开 `home` 的连线、通知比较器），再把方块换成 `leftover(id)`。把这一段抽成一个不带判断的内部函数，`lift` 和新命令都调它；`lift` 的行为不变。
- `Cmd::SetBlockEntity { pos, state, entity: Option<Arc<BlockEntity>> }`：照 `setBlockAndUpdate` 加 `loadStatic`。执行时复用 `Edits::set_load`：换方块，给了内容就 `Level::restore`，`viewers` 归零。`state` 对应的方块不带方块实体而给了内容：方块照摆，内容丢掉，写一条含位置的警告。

两条都在 `Edits::exec` 里执行（和 `SetBlock` 同一处），不算玩家命令，不触发破坏、掉落、放置事件。

为什么不给"放置状态"和"能不能放"的查询：这两个现在是 `Edits::placement_state`、`can_replace`、`survives`，都要 `&mut Level`，处理器的上下文是只读的，接不上。所以摆放命令收的是确切的状态，朝向由模组自己算（Non-Goals 第 7 条）。

### D10 去掉效果、放声音、挥手

- `Cmd::RemoveEffect(Effect)`：玩家命令，client 的 `apply` 里把这种效果从玩家身上去掉。
- `Cmd::PlaySound { name: Identifier, pos: DVec3, volume, pitch }`：世界命令，`Edits::exec` 里转给 `Level::sound_at`。
- `Cmd::Swing { offhand: bool }`：玩家命令。`apply` 够不着 `hands`，转成一条只在内存里的世界事件，`camera.rs` 处理世界事件的地方让那只手的挥手动画从头开始。

加效果还是用现有的 `Cmd::Potion`，不加"无粒子、无图标"的参数（Non-Goals 第 8 条）。

### D11 生物的拿走和放回

- `Cmd::RemoveMob(编号)`、`Cmd::AddMob { mob, pos }`。`mob` 是一份 `Mob` 的拷贝包在 `Arc` 里；`Cmd` 要能比较而 `Mob` 不能，照现有 `Shared` 的做法包一层、按指针比。
- 执行命令的地方（`Edits::exec`、client 的 `apply`）手里没有 `Mobs`。所以这两条命令执行时只是放进 `Level` 上一张只在内存里的待办表；`Mobs` 每刻更新开头（它已经在那里拿到 `&mut Level`，比如 `take_census` 旁边）把表取走执行。所以规格写的是"最迟在下一刻的生物更新之前生效"。
- 执行复用 `haul.rs` 的 `Mobs::lift`（去掉骑乘、拴绳的关系）和 `Mobs::set_beast`（按位置放进去、编号是新的）里的核心。两处现在带的搬运专用动作（`set_down`、放下时叫一声、标成不会消失）不属于 `Entity.remove`、`addFreshEntity`，新命令不做；抽公共部分时 `lift`、`set_beast` 的行为不变。
- 不触发生物生成、生物掉落、死亡事件。拿走时这只生物拴着的绳子照 `lift` 现在的做法掉出来。

### D12 客户端到服务端的消息

```rust
// 模组 init 里
let ping: Payload<i32> = reg.play_to_server::<i32>("ping", |value, actor, ctx| { ... });
// 客户端那边的代码（按键回调等）
ping.send_to_server(7);
```

- `Registrar::play_to_server::<T>(路径, 处理器) -> Payload<T>`：名字是 `<模组 id>:<路径>`，重名照现有注册项重名的路子报错停止启动。`T: Send + 'static`，不要求能序列化（单进程里不编码）。
- `Payload<T>` 能 `Clone`，里面是名字、这种消息的序号、指向 `Hooks` 里队列的 `Arc`。模组把它放进自己的状态里，客户端那边的回调拿它发。
- 队列在 `Hooks` 里，一条先进先出的表（不同种类的消息之间也按发出的先后）。
- 送达：client 每刻在 D6 那个函数之后、`player_tick` 之前把队列取走，逐条建上下文（和 `Level::fire` 一样带 `Sources`）、调处理器、执行交出的命令。不走刻就不取。
- 退出世界（触发 `LevelUnload` 的地方）清空队列。
- 注册的句柄是返回值，不经过 `modapi` 的客户端接口，所以 `crates/modapi/src/client.rs` 不用改。

### D13 写死的搬运和新事件的先后

这次不改写死的搬运，只把先后写明并用场景守住：

1. `start_use` 开头：搬着东西 → 放下并返回；潜行、空手、`lift` 成功 → 返回。这两步不触发右键方块事件、右键实体事件，也不触发破坏、放置事件（现在就是这样）。
2. 然后才是右键方块事件（`UseItemOn`），再是右键实体事件，再是生物的反应、物品的使用。

所以模组订阅了右键实体事件也拦不住写死的搬运；以后把 Carry On 迁成模组时把第 1 步删掉，由模组在这两个事件里做。

### D14 测试手段

- 测试模组写在测试文件里（照 `crates/sim/tests/scenario_mod_events.rs` 的做法），状态放在闭包捕获的 `Arc<Mutex<…>>` 里。
- sim 那一侧能测的（生物死亡、方块命令、读方块实体、去掉效果、放声音、生物命令）放 `crates/sim/tests/scenario_interaction_events.rs`、`scenario_world_access.rs`，用 `modtest::Game`。`Game::apply` 要照 client 的 `apply` 执行新命令，`Game::tick` 要调 D6 的分发和 D11 的待办表。
- client 触发的（右键实体、攻击、挖掘速度、捡起、丢出、重生、挥手、消息的送达先后）放 client 的 `#[cfg(test)]` 模块 `scenario_interaction_events`、`scenario_world_access`、`scenario_mod_payloads`，用 `crates/client/src/testkit.rs`。先看 `testkit.rs` 现有的能力，缺的（对着生物右键、左键，按丢弃键，死亡和重生）在测试辅助里补。
- 端到端只验"行为不变"：release 客户端的截图自测，加一个试玩视图走写死的搬运、打生物、丢和捡。新事件本身由场景测试守，测试模组不进 release 客户端。

### D15 和客户端线同时改的文件

客户端线第 2 段（世界里的渲染最小版，试点 Carry On 的画面部分）同时在 `rust-mc-wt\client-ui` 里做。两边都会碰 `crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/client/src/hooks.rs`、`camera.rs`、`main.rs`、`interact.rs`。规矩照第 1 段：

- 新类型、新逻辑放新文件（`crates/sim/src/hooks/interaction.rs`、`crates/sim/src/hooks/payload.rs`，client 这边新函数放 `hooks.rs` 末尾）。
- `Hooks` 的字段、`Registrar` 的方法、`Cmd` 的变体、`modapi` 的导出只在末尾加。
- `interact.rs`、`camera.rs`、`entities.rs`、`main.rs` 里只改必须改的那几行，不顺手整理周围的代码。
- 后合回 main 的一方在 merge main 时解决冲突，两边的新增都留着。

### D16 做不完时怎么砍

组的顺序是 1 准备、2 右键实体和攻击实体、3 挖掘速度、4 受伤死亡重生、5 读方块实体和两条方块命令、6 去掉效果放声音挥手、7 生物的拿走和放回、8 捡起和丢出、9 消息、10 收尾。目标 2026-12-25 00:00 前合回 main。2026-12-24 22:00 还没开始的组整组砍掉，从后往前砍（先 9，再 8、7、6……），第 2 组和第 10 组不砍。

砍一组时：把这一组对应的需求从规格里拿掉（一个能力的需求全没了就把目录拿掉），单独提交，说明里写依据 `docs/冲刺.md`；已经写了一半的代码不合进来；在 `debt.md` 和收尾说明里写清楚。

## Risks / Trade-offs

- [`strike`、`destroy_progress`、捡起循环都是热路径或手感相关，插事件时改了没人订阅时的行为] → 每个触发点先判 `has::<E>()`；规格"没有处理器时行为不变"的场景守着；第 2 组先写这几个不订阅的场景。
- [受伤、死亡、重生晚一刻触发，和 NeoForge 的"当场"不一样] → 规格里写明"最迟下一刻"；以后要做受伤之前的事件时得把总线传进 `Player::hurt`，那时一起改成当场。
- [`Player` 上的受伤表没人取会涨] → 有上限；client 和 `modtest` 每刻都取。
- [快照只在内存里，模组没法把搬着的东西存进存档] → Non-Goals 第 9 条；迁 Carry On 之前要先把方块实体的打包从 `save.rs` 挪到 sim。
- [`testkit.rs` 可能推不动"对着生物点""死了再重生"] → D14：缺的补测试辅助；实在测不到的场景在对照表里写明由哪一步覆盖。
- [`Cmd` 加了 7 个变体，别处对 `Cmd` 做穷尽匹配的地方编不过] → 加变体的那一组先 grep `crates mods` 里所有匹配 `Cmd` 的地方，一起改。
- [生物命令晚到下一刻的生物更新才生效，同一刻里后面的处理器还看得到那只生物] → 规格写明了时机；测试都推进 1 刻再看。
- [和客户端线在 `hooks/mod.rs`、`camera.rs`、`main.rs` 上冲突] → D15；后合回的一方解决。
- [时间只有一个晚上，9 个事件加 7 条命令加消息做不完] → D16 从后往前砍；前 4 组（事件）优先。

## Migration Plan

存档不动，没有迁移。新加的东西没人用时不走：回退就是回退合回 main 的那一个合并提交。
