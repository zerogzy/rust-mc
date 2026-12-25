# Design

## Context

- 前三步的设计在 `openspec/changes/archive/2026-12-25-compat-bridge/design.md`（下面写"一 Dn"）、`…-compat-bridge-2/design.md`（"二 Dn"）、`…-compat-bridge-3/design.md`（"三 Dn"）。一 D1（只有编号过边界，Rust 不持有 Java 对象）、一 D9（线程局部的上下文栈，出错只写一次日志、按没重写处理）继续有效。
- 引擎现成的（`mod-entities`、`mod-entity-ai` 两个变更做的）：`EntityTypeBuilder`、`EntityClass`、`Goal`、`GoalBehaviour`、`GoalCtx`、`AttributeSupplier`、`EntityFields`、`SpawnRule`、`BiomeModifierFn`（`sim/src/mob/types.rs`、`mob/ai/`），`EntityRenderer`、`EntityModel`、`LayerDefinition`（`modapi/src/client/`），客户端画模组生物在 `client/src/modmobs.rs`。移植版 `mods/waddles` 用的就是这一套，是对照基准。
- 对 Waddles jar 跑链接检查：53 个类，缺 308 条。
- jar 的事实（0.15.0 的字节码，`javap`）：
  - `AdeliePenguinEntity extends Animal`。`registerGoals` 加 10 条：0 `FloatGoal`；1 `EntityAIExtinguishFire`（继承 `PanicGoal`，速度 2.0，`canUse` 是 `(isBaby() || isOnFire()) && super.canUse()`）；2 `PanicGoal` 1.5；3 `BreedGoal` 0.8；4 `AvoidEntityGoal(PolarBear.class, 6.0, 1.0, 1.2)`；5 `TemptGoal(1.0, 鳕鱼和鲑鱼, false)`；6 `FollowParentGoal` 1.1；7 `RandomStrollGoal` 1.0；8 `LookAtPlayerGoal(Player.class, 6.0)`；10 `RandomLookAroundGoal`。
  - 类型：`CREATURE`、0.4×0.95、眼高 0.9、跟踪 64、间隔 1、`canSpawnFarFromPlayer`。属性：`Animal.createAnimalAttributes()` 加最大生命 8、移动速度 0.16。幼年尺寸是成年的 0.5 倍、眼高 0.5。
  - 重写了 `aiStep`（拿 `getX()` 和 `zo` 比，照搬的 bug；`moveFlipper` 永远是假，鳍不拍）、`getWalkTargetValue`、三个叫声、`isFood`、`shouldDropLoot`（读配置 `dropFish`）、`getBaseExperienceReward`、`getBreedOffspring`、`getDefaultDimensions`。没有重写存档读写，没有用 `SynchedEntityData`。
  - 注册走 jar 自带的多加载器辅助 `com.girafi.waddles.registration.*`，靠 `META-INF/services` 用 `ServiceLoader` 找实现，最后落到 `DeferredRegister`。
  - 渲染：两个层 `waddles:penguin#penguin`、`waddles:penguin_baby#penguin_baby`（后一个是前一个 `apply(new BabyModelTransform(Set.of("head", "beak")))`）；`PenguinRenderer extends AgeableMobRenderer`，影子 0.5，贴图按自定义名字和配置选，在 `textures/entity/penguin/` 下；`extractRenderState` 取副本的 `rotationFlipper`。
  - 生成：`RegisterSpawnPlacementsEvent` 登记 `ON_GROUND`、`MOTION_BLOCKING_NO_LEAVES`、`canPenguinSpawn`（脚下在标签里且亮度大于 8）、`AND`；群系修改器 `waddles:penguin_spawn` 的 `MapCodec` 用 `RecordCodecBuilder` 写，三个字段 `includeBiomes`、`excludeBiomes`、`spawn`，`modify` 在 `ADD` 阶段调 `MobSpawnSettings.Builder.addSpawn(type, weight, count)`。
  - 掉落表在 `data/waddles/loot_tables/`（复数），26.3 读不到，两种装法都不掉东西。

## Goals / Non-Goals

**Goals:** Waddles jar 走桥装上，和移植版逐项一致；测试模组 `rmc_test_mobs` 覆盖 Waddles 用不到的通用部分（直接继承 `Goal` 的、存档读写、`SynchedEntityData`、出错）。

**Non-Goals:** Java 写的 `PathNavigation`、`MoveControl`、`LookControl` 子类；Java 写的渲染层（`RenderLayer`）和不是 `LivingEntityRenderer` 的渲染器；`finalizeSpawn`、`mobInteract`、`getBreedOffspring`、`getBaseExperienceReward` 的重写（引擎不调，启动时写一条警告）；发射器行为；`Brain` 一套。没做的逐条记 `debt.md`。

## Decisions

### D1 Java 的类对到引擎的什么

| Java | 引擎 |
|---|---|
| `EntityType.Builder`、`DeferredRegister<EntityType>` | `Registrar::entity_type`，见 D2 |
| `EntityAttributeCreationEvent`、`AttributeSupplier` | `Registrar::entity_attributes` |
| `Mob` 子类的实例 | 引擎的 `Mob` 是主，Java 是副本，见 D3 |
| `goalSelector.addGoal`，原版 Goal 类 | `EntityClass::goal` 的 `Goal` 各项，见 D4 |
| 模组自己的 Goal 类 | `Goal::CustomWith`，见 D4 |
| `aiStep`、`getWalkTargetValue`、`shouldDropLoot` | `EntityClass::ai_step`、`walk_target_value`、`should_drop_loot_by`，见 D5 |
| `isFood`、叫声、`getDefaultDimensions` | 注册时用原型问一遍，变成 `food`、`sounds`、`baby_dimensions`，见 D5 |
| `addAdditionalSaveData`、`readAdditionalSaveData` | `EntityFields` 的 `save`、`read`，见 D3 |
| `RegisterLayerDefinitions`、`LayerDefinition` 一族 | `register_layer_definition`，见 D6 |
| `RegisterRenderers`、`LivingEntityRenderer` 子类、`EntityModel` 子类 | `register_entity_renderer`，见 D6 |
| `SpawnEggItem`、`BuildCreativeModeTabContentsEvent` | `spawn_egg_item`、`creative_tab_accept` |
| `SoundEvent` | 名字；声音文件由 `resources_from_jar` 读 |
| `RegisterSpawnPlacementsEvent` | `spawn_placement`，见 D7 |
| 群系修改器的 `MapCodec` | `biome_modifier_serializer`，见 D7 |

### D2 注册

`ModLoading` 收集时多收实体类型里 `Mob` 子类的那些、声音、群系修改器的 Codec。`commit` 时每个 `Mob` 类型：

1. 用 `EntityType.create` 造一个**原型**（不进世界，`level()` 是服务端那个），构造函数里 `registerGoals` 跑完，`goalSelector` 里就是这个类的 Goal 清单。原型造不出来（抛异常）的类型不注册，写一条错误，jar 的其余内容照常。
2. 发 `EntityAttributeCreationEvent`，取这个类型的 `AttributeSupplier`。Java 的 `AttributeSupplier.Builder` 记下起点（`LivingEntity`、`Mob`、`Animal`、`Monster` 的 `create…Attributes`）和之后 `add` 的每一项；起点对到引擎同名的起点，引擎没有的属性写警告跳过。
3. 用原型问一遍只和"是不是幼年"有关的东西（D5）。
4. 一次本地调用 `Native.registerMob` 把这些交给 Rust，Rust 拼成 `EntityTypeBuilder` 注册。Goal 清单里 Rust 认不出的原版类名登记成 `Goal::Other`（引擎已有的警告）。

类型全名、种类编号都是引擎的；Java 的 `EntityType` 记着引擎给的编号。同一个 jar 里不是 `LivingEntity` 的实体照三 D7 不变。

实现时定下来的几处（不改要求，只是先后和落点）：

- 提交的先后是声音、方块、**实体类型**、物品、方块实体类型、菜单、物品页、群系修改器的 Codec：刷怪蛋的物品属性里要拿到已经注册好的实体类型，所以实体类型排在物品前面。
- `EntityAttributeCreationEvent`、`BuildCreativeModeTabContentsEvent`（只发刷怪蛋那一页）、`RegisterSpawnPlacementsEvent`、`RegisterLayerDefinitions`、`RegisterRenderers` 都在这个模组提交的时候只对它自己发一次，不放在启动阶段的事件里：这些事件的结果要在引擎的注册表冻结之前交过去。
- 没给属性的类型照样注册、不带属性，引擎建注册表时照它现有的规矩报错（规格「生物类型和属性」的最后一句）。
- Goal 的 `isInterruptable`、`requiresUpdateEveryTick` 在原型的 Goal 上问一遍，只问直接继承 `Goal` 的和重写了这两个方法的。
- `getWalkTargetValue` 在原型上调（引擎打分时不带是哪一只）；没重写它的类型一律照 `Animal` 的分数。
- 同一个类型登记了多次生成位置规则的，只用第一条。
- 读亮度（`getRawBrightness`）在落脚点打分和生成规则里是引擎的值，在 Goal 的回调里是 0（引擎的 Goal 回调手里没有亮度）。
- 模组用 `ServiceLoader` 找自己的实现（多加载器模组的常见写法）：类装载器给得出各 jar 里的 `META-INF/services/…`，附着到 JVM 的线程把它设成上下文类装载器；模组构造之前它的 `FMLModContainer` 就登记进 `ModList`。

### D3 Java 副本

每只走桥的生物有一个 Java 对象。引擎这边在 `EntityFields` 里放 `JavaMob { handle }`（`handle` 是桥发的编号，放在 `Arc` 里，克隆共用一个）；第一次要进 Java 时（一般是进世界后的第一刻）才用 `EntityType.create` 建，建完如果存档里有它的数据就调一次 `readAdditionalSaveData`。`Arc` 掉了（生物没了、换世界）编号进一个待清队列，下次进 JVM 时清掉对应的 Java 对象。Rust 不持有 Java 对象的引用，只持有编号（一 D1）。

每次为这只生物进 Java 之前，把引擎这边的值填进副本：编号、位置、上一刻的位置（`xo`、`yo`、`zo`）、朝向、是不是幼年、生命、进世界几刻、在不在水里、落没落地。`isOnFire` 永远是假（引擎的生物不会着火）。副本的 `level().isClientSide()` 在每刻回调里是假，在渲染回调里也是假（只有一个副本，照服务端那个算）。`getCustomName` 永远是 `null`（引擎没有命名牌）。

Java 改副本的位置、朝向不会传回引擎（要动就走导航，D4）；`setBaby`、`setHealth`、`discard`、`hurt` 这类改引擎状态的这一步不接，调到了写一条警告。

存档：类重写了 `addAdditionalSaveData` 的，存的时候进一次 JVM，写出来的进引擎生物存档的字段那一块；没重写的不进 JVM、不存。`SynchedEntityData` 是副本里的一张表，`define`、`get`、`set` 都在 Java 里，不同步、不自动存（原版也不自动存）。

### D4 Goal

原型的 `goalSelector`、`targetSelector` 里每一条，按它的类分三种：

1. **就是原版类**（`getClass()` 是桥里的同名类）：读它记下的构造参数，变成引擎的 `Goal` 项。这次认 `FloatGoal`、`PanicGoal`、`BreedGoal`、`AvoidEntityGoal`、`TemptGoal`、`FollowParentGoal`、`RandomStrollGoal`（含 `WaterAvoidingRandomStrollGoal`，当成同一个，写进 debt）、`LookAtPlayerGoal`、`RandomLookAroundGoal`、`MeleeAttackGoal`、`NearestAttackableTargetGoal`、`HurtByTargetGoal`。`AvoidEntityGoal`、`LookAtPlayerGoal`、`NearestAttackableTargetGoal` 的 `Class` 参数换成实体类型全名（桥里每个原版实体类记着自己的类型名）。
2. **继承原版 Goal 类、重写了方法**：登记成 `Goal::CustomWith`，跑起来是一个包着引擎那条的壳。`canUse`、`canContinueToUse`、`start`、`stop`、`tick`、`isInterruptable`、`requiresUpdateEveryTick` 里重写了的进 JVM 调副本上那一条的方法，没重写的直接走引擎那条；Java 里的 `super.canUse()` 这些落到原版类的同名方法上，它是一个本地调用，回到引擎那条的实现（同一次调用栈里，用线程局部的"当前这条"找到）。`getFlags` 用引擎那条的。
3. **直接继承 `Goal`**：也是 `Goal::CustomWith`，没有里面那条，全部方法进 JVM；标志取原型上 `getFlags()` 的值。Goal 里能用的引擎能力这一步只接：`mob.getNavigation().moveTo(x, y, z, speed)`、`stop()`、`isDone()`，`mob.getLookControl().setLookAt(x, y, z)`，`mob.getJumpControl().jump()`，`mob.getRandom()`，`mob.level().getBlockState`，`mob.getTarget()`（只分有没有）。别的调到了写警告。

每只副本的构造函数也会跑 `registerGoals`，所以每只有自己的一套 Java Goal 对象；壳按"第几条"找到副本上对应的那条。副本的清单和原型对不上（条数或类不一样）时，这只的 Java Goal 全部不跑，写一条错误。

引擎要加的：`Goal::CustomWith { name, arg, new: fn(u32) -> Box<dyn GoalBehaviour> }`（`Custom` 的 `new` 不带参数，桥分不出是哪一条）；`ai::build_goal` 公开（壳要建里面那条）。

进 JVM 的次数：只有第 2、3 种和 D5 的回调进。Waddles 一只企鹅每刻：`aiStep` 一次；`EntityAIExtinguishFire.canUse` 隔一刻问一次，条件不成立时不调 `super`；走动选点时 `getWalkTargetValue` 每个候选点一次。

### D5 每刻回调和注册时问一遍的东西

- `aiStep` 重写了的：`EntityClass::ai_step`，每刻进一次 JVM；Java 的 `super.aiStep()` 什么都不做（引擎自己走物理）。
- `getWalkTargetValue` 重写了的：`walk_target_value`，Java 拿到的 `LevelReader` 能读方块状态和亮度；`super` 落到 `Animal`、`Monster` 的引擎实现。引擎要加：`WalkTarget` 给出种类和读方块。
- `shouldDropLoot` 重写了的：`should_drop_loot_by`，在**原型**上调（引擎的这个回调不带是哪一只）。Waddles 只读配置，结果一样；依赖实例状态的会不对，记 debt。
- `isFood`：注册时拿 Java 知道的每一种物品各问一次，是的进 `food`。和物品上的数据有关的写法会不对，记 debt。`TemptGoal` 的 `Ingredient` 同样摊成物品名单。
- 叫声：原型上先设成年、再设幼年各问一次 `getAmbientSound`，得 `ambient`、`baby_ambient`；`getHurtSound`、`getDeathSound` 各问一次。只和"是不是幼年"有关的结果一样，别的记 debt。
- `getDefaultDimensions`：原型设成幼年问一次，和类型的尺寸相除得 `baby_dimensions` 的倍数，眼高直接用。
- 引擎不调的重写（`getBreedOffspring`、`getBaseExperienceReward`、`finalizeSpawn`、`mobInteract`、`tick`、`customServerAiStep`……）：启动时每个类写一条警告列出来。

### D6 模型和渲染

Java 的 `MeshDefinition`、`PartDefinition`、`CubeListBuilder`、`PartPose`、`LayerDefinition`、`MeshTransformer`、`BabyModelTransform` 是真的数据结构（照原版 26.3 的同名类），`apply` 在 Java 里跑。启动时发 `RegisterLayerDefinitions`，每个登记的层调一次供应函数，把结果（零件树、每个零件的姿势和方块、贴图宽高）摊成数组给 Rust，Rust 用引擎的 `LayerDefinition` 接口重建、登记。引擎要改：`register_layer_definition` 收闭包（现在是函数指针，带不进数据），原有调用不用动。

发 `RegisterRenderers`，每个类型的 `EntityRendererProvider` 在引擎造渲染器时调一次：`context.bakeLayer(层名)` 在 Java 里给一棵 Java 的 `ModelPart`（只有姿势和子零件），同时记下这个模型用的是哪个层。Rust 这边的渲染器是 `JavaRenderer`，手里是两棵（`AgeableMobRenderer`）或一棵引擎的 `ModelPart`，由对应的层烘焙。

每帧每只：`extract_render_state` 里进一次 JVM，传引擎填好的渲染状态（幼年、走路动画的位置和速度、头的左右和俯仰、存在几刻……）和副本编号，Java 里依次：填 Java 的渲染状态、调渲染器的 `extractRenderState(副本, 状态, partialTick)`、`getTextureLocation(状态)`、选模型（`AgeableMobRenderer` 幼年用幼年的）、`resetPose`、`setupAnim(状态)`，把贴图（渲染器见过的第几张）和所有零件的姿势一次拿回来。后面引擎调的 `get_texture_location`、`model`、`setup_anim` 用这次拿回来的结果，不再进 JVM。副本还没建（这只还没走过一刻，或者类里没有任何每刻回调）时在画它的时候建，建不出来这一帧不画。原先写的是"还没建就不画"，试玩视图 `entities:show` 里按住不动的企鹅因此一只都不画，所以改了。

贴图要先声明才进图集：声明这个模组 jar 里 `assets/*/textures/entity/` 下的全部 png。渲染器回答了别处的贴图时，引擎已有的处理是警告一次、用第一张。

### D7 生成

- 生成规则：`RegisterSpawnPlacementsEvent.register` 的谓词存在 Java，`spawn_placement` 登记一个通用的 Rust 函数，按种类找到谓词，进 JVM 调。Java 拿到的 `ServerLevelAccessor` 能读方块状态和亮度。引擎要加：`SpawnCtx` 给出种类、位置和读方块。`SpawnPlacementType`、`Heightmap.Types`、`Operation` 按名字对到引擎的同名项，引擎没有的写警告、这条规则不登记。
- 群系修改器：桥里有一个只管读的小 Codec 实现（`Codec`、`MapCodec`、`RecordCodecBuilder`、`Either`、`DataResult`，够 jar 用到的那些组合），jar 登记的 `MapCodec` 能把数据包里的 json 读成它的 `BiomeModifier` 对象。`biome_modifier_serializer` 登记一个通用的 Rust 函数：按类型名找到 Codec，读出对象，在 `ADD` 阶段对引擎给的那个群系调一次 `modify`，把 `addSpawn` 收到的项变成 `SpawnerData`。`HolderSet<Biome>.contains` 问引擎的 `BiomeLookup::is_in`。读不出来、`modify` 抛异常时这一份修改器不生效，写一条错误。

### D8 出错

照一 D9：Java 回调抛异常，写一次错误（带类型全名和方法名），这次调用按"没重写"处理（`canUse` 是假，`getWalkTargetValue` 照 `Animal`，渲染那一帧不画）；同一只同一个方法连着出错不重复写。副本建不出来的那只，以后每刻都不进 JVM，按没有 Java 回调的生物走。

### D9 测试和对照

- 测试模组 `testmod/rmc_test_mobs`：规格里的 `hopper`（类里的回调、存档读写、`SynchedEntityData`、模型和渲染器）之外，每件事另有一种生物，互不干扰：`plain`（只有原版 Goal，看不进 JVM）、`scaredy`（继承 `PanicGoal` 重写 `canUse`）、`jumper`（直接继承 `Goal`，会跳）、`walker`（直接继承 `Goal`，用导航）、`broken`（原型造不出来）。会抛异常的开关是三个物品，对空使用一次翻一次。「层没登记」会让客户端内容建不起来，单独放在 `testmod/rmc_test_mob_nolayer`。
- `tests/scenario_compat_bridge_mobs.rs`（规格 `compat-bridge-mobs`、`-mob-spawn` 里不要客户端的场景）；渲染的场景测试在 `tests/scenario_compat_bridge_mob_render.rs`，不开窗口，直接造渲染器、调一帧、比零件姿势。
- `tests/jar_compat_bridge_waddles.rs`（读本机 jar，进 `tools/ci/test.ps1` 本机清单，找不到 jar 失败）：同一进程里走桥的类型表和移植版 `waddles::init` 注册出来的逐项比（尺寸、属性、Goal 清单、食物、叫声、幼年尺寸、刷怪蛋、生成规则、群系修改器读同一份 json 的结果、两个层烘焙出来的零件和面、同一个渲染状态下的贴图和零件姿势）。类型表一个进程只能装一次，所以移植版那一半另起一个测试进程导出成文本再比，或者两边各自和同一份期望值比；实现时选能跑通的那种，写进测试文件头。
- 试玩视图：`bridge-play:penguin-egg`、`penguin-tempt`、`penguin-hit`、`penguin-breed`，走真实输入；现有 `entities:show`、`entities-play:egg|tempt|hit` 不带 `waddles`、带 jar 再各跑一遍。

## Risks / Trade-offs

- 注册时问一遍（食物、叫声、幼年尺寸）不是原版的"每次问"。只和幼年有关的模组结果一样；别的会不对。换来的是这些地方不用每次进 JVM，也不用改引擎的静态表。记 debt。
- 渲染每帧每只进一次 JVM，数量多了会贵。先量，记 `bench.md`，不设线。
- 只有一个副本，原版服务端、客户端各一个。读写同一个字段的模组（服务端改、客户端读但没同步）在原版里客户端读不到，这里读得到。Waddles 的 `rotationFlipper` 永远是 0，看不出差别；记 debt。
- 小 Codec 只管读、只有用到的组合。别的模组用到没有的组合会链接不上，链接检查会报出来。

## Open Questions

没有要用户定的。
