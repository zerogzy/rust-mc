# Design

原版指 `reference/原版源码-26.3`，NeoForge 指 `reference/NeoForge-26.3`。

## Context

- 生物是 `Mobs::list` 里的普通结构体，行为在 `mob/brain.rs` 的 `think` 里按写死的优先级往下试。模组类型的 Goal 在启动时换算成 `Spec` 的几个数（mod-entities D4），换算不了的写警告。
- 事件处理器只读世界、交命令，不直接改世界（mod-event-bus）。
- `Player::hurt(原因, 伤害)` 有几十个调用方，手里没有事件总线；玩家的受伤、死亡事件现在是事后每刻分发（mod-interaction-events D6）。

## Goals / Non-Goals

目标见 proposal.md。

Non-Goals（收尾时逐条抄进 `debt.md`）：

1. 寻路算法不改：直线走得通就直走，走不通用现有的 A*（每次最多 220 格、每刻共 600 格）。原版 `Path` 的节点、代价、`PathType` 不搬，模组不能换导航。
2. 实体不同步到别的客户端（没有多客户端）；`SynchedEntityData` 不做，渲染直接读同一只生物。
3. 不给生物起名，`custom_name` 照旧永远是 None。
4. 原有 23 种生物不换成 Goal 系统，也不能往它们身上加 Goal（`EntityJoinLevelEvent` 里 `addGoal` 的写法）。
5. 其余原版 Goal（`LeapAtTargetGoal`、`RangedAttackGoal`、`OpenDoorGoal`、`WaterAvoidingRandomStrollGoal` 等）不做；登记 `Goal::Other` 照旧写警告。模组可以自己写。
6. `Brain`、`Behavior`、`Sensor` 那一套（村民、悦灵用的）不做。
7. 玩家没有属性表：护甲、韧性、击退抗性照旧来自身上的盔甲，不能给玩家加修饰符。
8. 其余属性（`attack_knockback`、`attack_speed`、`step_height`、`scale` 等）登记了不用。
9. 模组生物不带装备，护甲只看属性。
10. 伤害容器的减伤修改器（`addReductionModifier`）、`LivingShieldBlockEvent`、`LivingKnockBackEvent`、`LivingUseTotemEvent` 不做。
11. 玩家受伤前的事件里读不到方块实体（见 D9）。
12. 受伤以后玩家那边的 `LivingDamagePost` 照旧最迟下一刻分发，先后是「受伤后 → 死亡」，和 NeoForge 的「死亡 → 受伤后」相反：`interaction-events` 的现行场景这么定的。生物那边照 NeoForge。
13. 性能只在收尾和 main 对照跑一次。

## Decisions

### D1 谁用 Goal 系统

模组类型（编号 ≥ 23）全部用；原有种类照旧走 `think`。两条路在 `tick_one` 里按 `kind.is_builtin()` 分，原有种类多一次判断，别的不变。

长大、求偶倒计时、随口叫一声，两边共用 `think` 开头那一段。模组类型每刻都想（原版没有「远的少想」），不受 2 刻、8 刻的分档影响；出了模拟范围照旧冻住。

现行 `entity-types`、`waddles` 规格的场景都留着，测试不改断言。

### D2 GoalSelector

`mob/ai/selector.rs`，照 `GoalSelector.java`：

- `tick`：先停掉在跑而（标志被禁用，或 `can_continue_to_use` 为假）的；清掉占着标志但没在跑的；再按加入的先后看没在跑的：标志没禁用、每个标志的占用者都能被换下（`is_interruptable` 且新的优先级数字更小）、`can_use` 为真 → 停掉占用者、占住标志、`start`；最后 `tick` 所有在跑的。
- 节拍照 `Mob.serverAiStep`：`(刻数 + 编号) % 2 != 0` 且刻数 > 1 时，只 `tick` 那些 `requires_update_every_tick` 的；否则目标选择器、行为选择器先后各走一次完整的 `tick`。刻数从这只生物进世界起算，所以第 1 刻总是完整的。
- `adjusted_tick_delay(n)`：每刻更新的原样，否则 `ceil(n / 2)`；`reduced_tick_delay(n)` 总是 `ceil(n / 2)`。
- 标志 `MOVE`、`LOOK`、`JUMP`、`TARGET`，能禁用（`set_control_flag`）。

### D3 模组写 Goal

登记照旧用 `EntityClass`：`.goal(优先级, Goal)`，新增 `.target_goal(优先级, Goal)`。`Goal` 枚举加 `MeleeAttack`、`NearestAttackableTarget`、`HurtByTarget` 和 `Custom { name, new }`；`new` 是 `fn() -> Box<dyn GoalBehaviour>`，每只生物第一次想的时候各造一份，状态放在自己的结构体里。

`GoalBehaviour` 照 `Goal.java`：`flags`、`can_use`、`can_continue_to_use`（默认等于 `can_use`）、`is_interruptable`（默认真）、`start`、`stop`、`tick`、`requires_update_every_tick`（默认假）。每个方法拿到 `&mut GoalCtx`。

`GoalCtx` 是「这只生物加它看得见的世界」，内置的 Goal 也只用它，不走后门：

| 方法 | 原版 |
|---|---|
| `mob()`、`position()`、`tick_count()`、`random_int(n)`、`random_float()` | `mob`、`position`、`tickCount`、`getRandom` |
| `block(p)`、`clock()` | `level().getBlockState`、`getDayTime` |
| `target()`、`set_target(t)`、`last_hurt_by()` | `getTarget`、`setTarget`、`getLastHurtByMob` |
| `entity(t)`、`nearest(种类, 范围, 条件)`、`player()` | `getNearestEntity`、`getNearestPlayer` |
| `move_to(p, 速度)`、`stop_navigation()`、`navigation_done()`、`set_speed(速度)` | `PathNavigation` |
| `look_at(p)`、`has_line_of_sight(t)`、`within_melee_range(t)`、`do_hurt_target(t)`、`jump()` | `LookControl`、`Sensing`、`isWithinMeleeAttackRange`、`doHurtTarget`、`JumpControl` |
| `attribute_value(a)`、`add_modifier`、`remove_modifier` | `getAttributeValue`、`AttributeInstance` |
| `data::<T>()`、`data_mut::<T>()`、`get_data(附件)`、`set_data(附件, 值)` | 实体的字段、`IAttachmentHolder` |
| `cmd(命令)`、`play_sound(名字, 音量, 音高)` | 改世界的事（照处理器的规矩交命令） |

目标是 `EntityRef::{Player, Mob(编号)}`。目标死了、不在了，`target()` 是 None。Goal 对象不随 `Mob::clone`、不进存档（原版读档也是重新 `registerGoals`）。

### D4 内置 Goal

`mob/ai/goals.rs`，逐个照原版同名类，数值写在代码注释里。需要说明的：

- 类名换种类：`"minecraft:player"`、原有种类和模组类型的全名。引擎没有的种类（`minecraft:polar_bear`）启动时照旧写一条含类型全名和 Goal 类名的警告，这条 Goal 照常登记、永远找不到目标。
- 随机取点照 `DefaultRandomPos`、`RandomPos`（10 次里取 `getWalkTargetValue` 最大的）。原版在平地上有三成机会一次也取不到，下一次再试；`PanicGoal` 在这里最多连试 8 轮，因为现行场景要求挨打后过 1 刻就在逃。
- `EntityClass::walk_target_value(f)` 对应子类重写 `getWalkTargetValue`；不写时照 `Animal`：脚下是草方块 10，否则亮度减 0.5。
- 看的动作用引擎现有的转头（每刻 10 度，扭过 45 度身子跟着转），不搬 `LookControl`、`BodyRotationControl` 的数值。
- `MeleeAttackGoal` 打玩家走 `Out::hits`，打生物走 `Mobs::hurt_from`，伤害是 `attack_damage` 属性。
- `PanicGoal` 的条件照 `PANIC_CAUSES` 标签：引擎的伤害原因逐个对照，摔落、溺水、窒息、饿、虚空不算；受伤 40 刻后不再算。引擎自己加的原因（电线、刺网、机器）标签里没有，不算。
- 行为的样子（`Mob::doing`、`pace`）由在跑的 Goal 决定，场景测试照旧能看。

### D5 生物的附加数据

`Mob` 加一个 `ext: Option<Box<Ext>>`（一个指针，原有种类是 None，不挤热字段）：Goal 状态、受伤的记忆、模组字段、附件、修饰符。模组类型在进世界时建好（`add`、`add_fresh`），渲染第一帧就读得到。`Ext` 的 clone 复制字段、附件、修饰符，不复制 Goal 状态。

### D6 实体的字段

`EntityClass::fields(EntityFields::of::<T>(T::new).save(f).read(g))`。`T` 是模组自己的结构体，对应 Java 实体类里声明的字段；`f(&T, &mut Map)` 对应 `addAdditionalSaveData`，`g(&mut T, &Map)` 对应 `readAdditionalSaveData`；不写 `save`、`read` 的不进存档。读取用 `Mob::data::<T>()`。

`EntityClass::ai_step(f)` 对应子类重写的 `aiStep`，在这一刻走完以后调，拿到 `&mut GoalCtx`。引擎没有客户端、服务端之分，原版写在 `isClientSide` 里的也在这里跑一次。

### D7 附件和存档

- `Holder::Entity(编号)`；`Cmd::SetData` 用它时是世界命令，最迟在下一刻的生物更新之前生效，那只不在时丢掉。
- 读：处理器从事件里的生物读（`Mob::get_data`、`has_data`）。`Ctx::data(Holder::Entity(..))` 只在生物那一侧触发的事件里查得到，别处是默认值。
- `MobData` 加三个可选字段：`attachments`（同玩家的写法）、`mod_data`（D6 的 Map）、`modifiers`（永久修饰符）。都空的时候不写，旧存档照读，不升版本。
- 读档认不得的附件 id 写警告后跳过；`mod_data` 交给 `g`，缺字段由模组自己处理；认不得的属性名跳过、写警告。
- `CarryData::Beast` 用同一个 `MobData`，搬着的生物也留得住。

### D8 属性

`Attribute` 加 `AttackDamage`、`Armor`、`ArmorToughness`、`KnockbackResistance`。`AttributeSupplier` 加 `mob()`（`createMobAttributes`）、`monster()`（再加攻击伤害 2）。范围照 `Attributes.java`：最大生命 1～1024、移动速度 0～1024、攻击伤害 0～2048、护甲 0～30、韧性 0～20、击退抗性 −2～1、跟随范围 0～2048。

`AttributeModifier { id, amount, operation }`，`ModifierOperation::{AddValue, AddMultipliedBase, AddMultipliedTotal}`。值照 `AttributeInstance.calculateValue`：基础值加全部 `AddValue` 得 b；加上 b × 每个 `AddMultipliedBase`；再逐个乘 `1 + AddMultipliedTotal`；最后夹进范围。同一个 id 再加一次换掉旧的（照 `addOrUpdateTransientModifier`、`addOrReplacePermanentModifier`）。永久的进存档，临时的不进。

- 加：`GoalCtx` 或 `Cmd::AddAttributeModifier { mob, attribute, modifier, permanent }`；去：`Cmd::RemoveAttributeModifier`。对原有种类也有效，基础值取 `Spec`（护甲、韧性、击退抗性是 0，跟随范围 16）。没加过修饰符时原有种类的算法一个数不变。
- 最大生命变小时血量跟着压下来（照 `onAttributeUpdated`）。
- 护甲照 `CombatRules.getDamageAfterAbsorb`，标了 `bypasses_armor` 的原因不减；击退乘 `1 - 击退抗性`，乘完小于等于 0 就不动。

### D9 伤害事件

类型放 `hooks/damage.rs`。

| 类型 | NeoForge | 字段 |
|---|---|---|
| `LivingIncomingDamage` | `LivingIncomingDamageEvent` | `entity`、`source`、`original_amount`、`amount`（可改）、`invulnerability_ticks`（可改，默认 20）、`cancel` |
| `LivingDamagePre` | `LivingDamageEvent.Pre` | `entity`、`source`、`original_damage`、`new_damage`（可改） |
| `LivingDamagePost` | `LivingDamageEvent.Post` | `entity`（原来是 `actor`）、`source`、`original_damage`、`new_damage` |
| `LivingDeath` | `LivingDeathEvent` | `entity`、`source`、`cancel`、`set_health` |

`source` 是现有的 `Cause`，加 `PlayerAttack`、`Generic` 两个。`LivingDeath.source` 照旧是 `DeathSource`。处理器不能直接改实体，所以取消死亡时用 `set_health` 说留多少血（对应原版处理器里的 `entity.setHealth(x)`）；取消了又没给的，血量还是 0，照原版走 20 刻死亡动画后消失，不掉东西；玩家没有这种状态，照样死。

`amount`、`new_damage` 改成负数当 0，NaN 和无穷当 `f32::MAX`（照 `hurtServer`）。

**生物**（`Mobs::hurt_from`、`wound`）：活着 → 受伤前事件（取消就返回假，不进无敌时间、不击退）→ 无敌时间（照旧：剩 10 刻以上不受伤）→ 护甲 → 抗性 → 扣血前事件 → 扣血 → 击退、叫声、还手 → 死亡（死亡事件 → 掉落）→ 扣血后事件。上下文照旧不带世界和玩家的附件。没人订阅时一次分配也没有。`Mobs::hurt` 六个参数的写法留着，原因按「谁打的」推。

**玩家**：`Player::hurt` 里没有总线和世界。做法：

- `Player` 加 `bus: Option<Box<DamageBus>>`：事件总线、手上身上的物品、世界附件的拷贝、时间天气、生物数量、一路自己的随机数、处理器交出的命令。client 每刻开头同步一次；这四个事件都没人订阅时是 None，`hurt` 和原来一样。
- 新方法 `hurt_in(&dyn View, 原因, 伤害)`；`hurt(原因, 伤害)` 留着，等于给一个全是空气的世界。游戏里手上有世界的调用方全部换成 `hurt_in`。两类手上没有世界的仍用 `hurt`：吃辣椒（`vitals.rs` 的 `consume`）、模组效果回调里的扣血（`effect.rs`），记进 `debt.md`。测试和试玩视图里的不动。
- 先后：现有的免疫、无敌效果、躲闪检查 → 受伤前事件 → 无敌时间 → 护甲、爆炸、抗性 → 扣血前事件 → 黄心、饱腹护盾 → 扣血 → 重金属顶死 → 死亡。
- 死亡事件改在 `hurt_in` 里当场触发才拦得住：先把攒着的受伤记录（含致死这一下）发掉，再发死亡事件，先后和现行场景一样；发过的不再由 `life_events` 发第二次。没有 `bus`（测试直接调 `hurt`）时照旧事后分发，那时取消不了。
- 命令攒在 `bus` 里，`hooks::drain` 和 `life_tick` 取走执行，最迟在下一刻。

放弃的做法：把总线和世界加进 `hurt` 的参数（测试和几十处调用都要改，而且多数调用方手里没有物品栏）；伤害先排队再结算（返回值「有没有真的受伤」管着击退和音效，改成异步会改手感）。

### D10 渲染状态

`LivingEntityRenderState` 加 `data: RenderData`（按类型存，默认空）。`EntityRenderer` 加默认空的 `extract_render_state(&mut self, mob, state, partial_tick)`，对应子类重写的 `extractRenderState`；`AgeableMobRenderer::extract(f)` 登记它。引擎填完自己的字段后调。用结构体字面量建渲染状态的测试各加一行 `data: Default::default()`。

### D11 试点

**Waddles**（对照 0.15.0 的字节码）：

- 10 条 Goal 照旧登记，改由选择器跑；`EntityAIExtinguishFire` 是带条件的 `Panic`。北极熊那条照旧写警告。
- `getWalkTargetValue`：脚下在 `waddles:penguin_spawnable_blocks` 标签里是 10，否则照 `Animal`。
- 字段 `rotationFlipper: short`、`moveFlipper: boolean`（不进存档，jar 没有存）；`aiStep` 照抄：`x != zo && moveFlipper` 时加一。`moveFlipper` 没有地方改成真，所以一直是 0：jar 就是这样，照搬。
- `PenguinRenderState.rotationFlipper` 从字段取，模型从渲染状态取，去掉常量。

**Carry On**（`CommonEvents.playerAttack` → `CarryOnCommon.onPlayerAttacked`）：受伤前事件，实体是玩家，配置 `dropCarriedWhenHit` 开着或者原因是卡在墙里，而且搬着东西 → 放下（现有的 `Cmd::LegacyCarryPlace`）。优先级默认、不取消伤害。

### D12 测试模组和试玩

测试模组写在 `crates/modtest/src/testai.rs`，id `rmc_test_ai`，外观借 Waddles 的模型和贴图。client 加 cargo 特性 `testmods`（和 `mod-worldgen` 的同名、同写法），开了才把它编进去，发布的游戏里没有。注册：

- `stalker`：怪物，血 20、速度 0.25、攻击 3、跟随范围 16；`MeleeAttackGoal(1.0, false)`、`RandomStrollGoal`、`LookAtPlayerGoal(8)`、`RandomLookAroundGoal`；目标 `HurtByTargetGoal`、`NearestAttackableTargetGoal(player)`。
- `coward`：躲 `stalker`；`brute`：护甲 20、击退抗性 1；`tinker`：自己写的 Goal、字段、附件。
- 开关类的处理器（取消、改伤害）放在测试文件里。

试玩视图 `--ui-test ai-play:<chase|guard>`（`play_ai.rs`），要用 `testmods` 特性编的 client：`chase` 生存模式站着，`stalker` 从 10 格外走过来打中玩家，玩家挥剑还手打死它；`guard` 玩家打 `brute`，看护甲减伤和不被击退。失败非 0 退出。

## Risks / Trade-offs

- [模组生物从写死的行为换成 Goal 系统，企鹅的手感会变] → 更接近 jar；现有场景测试不动，另跑展示清单的四个企鹅视图。
- [受伤前事件里读方块实体读不到] → 写进接口注释和 `debt.md`；试点用不到。
- [每刻同步 `bus` 要拷贝物品和附件] → 没人订阅时不建；订阅时每刻几次小拷贝。
- [`Mob` 变大一个指针] → 收尾跑 `bench_hooks` 对照。
- [试玩用的客户端多开了一个特性，和发布的不是同一个 exe] → 展示清单和跑分用不带特性的那个跑。

## 砍线

按这个顺序砍，砍了记 `debt.md`：试玩视图 `guard`；`HurtByTargetGoal` 的叫同伴；`LivingDamagePre`；临时修饰符以外的 `GoalCtx` 便利方法。不砍：选择器、自己写 Goal、点名的六个 Goal、字段和附件存档、点名的四个属性、受伤前事件和死亡取消、两个试点、`chase` 试玩。
