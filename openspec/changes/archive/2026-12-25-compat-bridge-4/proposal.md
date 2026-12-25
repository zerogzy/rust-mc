# Proposal

## Why

兼容桥前三步让 jar 里的方块、物品、事件、配置、方块实体、菜单、界面、座位能用了，但带生物的模组还装不上：`Mob` 的子类加不进世界，没有 AI、属性、模型和渲染器。最终目标是模组的原 jar 放进 mods 文件夹就能用，生物是内容模组里最常见的一类。这一步把它接上，用 Waddles 的原 jar（`Waddles-neoforge-26.3-0.15.0.jar`）和移植版 `mods/waddles` 逐项对照来验收。对这个 jar 跑链接检查：53 个类，缺 308 条（类 125、字段 36、方法 128、模组重写而桥里没有的 19）。

## What Changes

- 实体类型和属性：`EntityType.Builder` 的各项、`Mob`、`PathfinderMob`、`AgeableMob`、`Animal` 父类链、`AttributeSupplier`、`EntityAttributeCreationEvent`，对到引擎的 `Registrar::entity_type`、`entity_attributes`。
- 每只走桥的生物在 Java 里有一个副本对象（位置、朝向、幼年这些每次进 Java 前由引擎填），随生物建、随生物没；`SynchedEntityData` 和模组自己的字段留在副本里，`addAdditionalSaveData`、`readAdditionalSaveData` 进引擎的存档。
- AI：原版自带的 Goal 类只当数据，对到引擎已有的 `Goal`，不在 JVM 里重跑；继承原版 Goal 并重写了方法的，重写的方法进 JVM，`super` 调回引擎；直接继承 `Goal` 的整条在 JVM 里跑。`aiStep`、`getWalkTargetValue`、`shouldDropLoot` 重写了的回 JVM。
- 模型和渲染：`RegisterLayerDefinitions`、`RegisterRenderers`、`LayerDefinition` 一族在 Java 里是数据，烘焙交给引擎的模型分层；每帧每只进一次 JVM，跑 `extractRenderState`、`getTextureLocation`、`setupAnim`，零件姿势拷回引擎。贴图从 jar 读。
- 刷怪蛋（`SpawnEggItem`）、物品页（`BuildCreativeModeTabContentsEvent`）、声音（`SoundEvent`）、生成规则（`RegisterSpawnPlacementsEvent`）、群系修改器（jar 登记的 `MapCodec`，配一个只管读的小 Codec 实现）。
- Waddles jar 的链接检查清零，或者剩下的逐条写明为什么不影响。
- 试玩视图 `bridge-play:penguin-*` 一组；现有四个企鹅视图换成走桥再各跑一遍。
- 量一次时间和内存，和移植版并排，记 `bench.md`。

引擎接口要加的几处（都是只加不改语义）：`Goal` 多一种带参数的自定义项；`SpawnCtx`、`WalkTarget` 多给种类、位置和读方块；模型层的登记从函数指针放宽到闭包。

不做：带 Mixin 的模组；别的生物模组；Java 写的寻路、移动控制、怪物的攻击目标 Goal（引擎已有的那几种照样对得上）；发射器放刷怪蛋；模组的网络包；`compat-bridge-3` 的其余欠账。

## Capabilities

### New Capabilities

- `compat-bridge-mobs`：走桥的生物，类型、属性、Java 副本、存档、Goal、每刻回调、出错。
- `compat-bridge-mob-render`：走桥生物的模型层、渲染器、每帧动画、贴图。
- `compat-bridge-mob-spawn`：刷怪蛋、物品页、声音、生成规则、群系修改器。
- `compat-bridge-waddles`：Waddles 原 jar 和移植版一致，试玩。

### Modified Capabilities

没有。

## Impact

- 代码：`crates/jvmbridge`（主要：`src/mob.rs`、`src/goal.rs`、`src/render.rs`、`src/spawn.rs` 和 Java 同名类）；`crates/sim`（`mob/types.rs`、`mob/ai/` 几处加字段和一个枚举项）；`crates/modapi`（`client/entity.rs` 层登记收闭包）；`crates/client`（`modmobs.rs` 跟着改两行、试玩视图）；`tools/ci/test.ps1`。
- 依赖：不加外部依赖。
- 玩家能感知的变化：不写 `--mods waddles` 时，Waddles jar 从"装不上、跳过"变成企鹅可用。
- 存档：格式不动。走桥企鹅的类型名和移植版相同（`waddles:adelie_penguin`），两种装法的存档能互相打开。
