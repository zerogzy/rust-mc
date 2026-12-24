# Proposal

## Why

模组接口现在注册不了生物。生物的种类是 sim 里一个写死 23 项的枚举（`crates/sim/src/mob/kind.rs` 的 `Kind`），模型和贴图是编译进客户端的两份文件（`crates/client/data/mobs.bin`、`mobs.png`），用哪个模型、怎么摆姿势是 `crates/client/src/mobs.rs` 里按种类写死的两个 `match`。模组想加一种生物，这三处都没有入口。

这是三天冲刺（`docs/冲刺.md`，截止 2026-12-26 06:36）展示清单的第 7 项「模组生物」。试点是 Waddles 0.15.0（NeoForge 26.3）的阿德利企鹅：它只有一个继承 `Animal` 的实体类、一个 8 个零件的模型、4 张 32×32 的贴图、4 个声音，没有 Mixin，用到的 NeoForge 接口正好是"注册一种动物"最小的那一套。

## What Changes

- sim 侧：`Kind` 从写死的枚举改成运行时编号。原有 23 种的名字（`Kind::Cow` 这些）留成关联常量，编号 0～22 不变，数值、行为、存档里的短名逐项不变。
- 注册实体类型（名字和语义照 NeoForge 26.3 / 原版 26.3）：
  - 类型本身（`EntityType.Builder`：分类、尺寸、眼高，全名 `命名空间:路径`）
  - 默认属性（`EntityAttributeCreationEvent.put`：最大生命、移动速度）
  - 实体类里写的东西（照继承 `Animal` 的类）：`registerGoals` 里的 Goal 清单、`isFood`、幼体的尺寸、要不要掉落、叫声
  - 刷怪蛋物品（`SpawnEggItem` 加 `Item.Properties.spawnEgg`），放进原版的刷怪蛋物品页（`BuildCreativeModeTabContentsEvent.accept`）
- Goal 不造新系统：模组照原版的类名、优先级、参数登记，引擎把认得的几种（`PanicGoal`、`BreedGoal`、`TemptGoal`、`FollowParentGoal`、`RandomStrollGoal`）换算成现有行为链的开关；认不得、换算不了的启动时写一条警告，不起作用。
- 模组生物在存档里写全名，存档格式不动。读档时遇到没有注册的名字（模组卸掉了），丢掉这些生物并写一条警告。
- 客户端侧（接口放 `modapi::client`，挂在 `mod-client-ui` 加的扩展槽上）：
  - 模型层定义（`MeshDefinition`、`PartDefinition`、`CubeListBuilder`、`PartPose`、`LayerDefinition`、`BabyModelTransform`）和登记（`EntityRenderersEvent.RegisterLayerDefinitions`）
  - 渲染器登记（`EntityRenderersEvent.RegisterRenderers`、`AgeableMobRenderer`）、每帧摆姿势（`EntityModel.setupAnim`，拿到的是照 `LivingEntityRenderState` 填的状态）
  - 贴图从模组 jar 读进生物图集；`gfx` 的骨骼绘制不改
- 试点模组 `mods/waddles`：照 jar 字节码手工移植 `AdeliePenguinEntity`、`PenguinRegistry`、`PenguinModel`、`PenguinRenderer`，加进模组列表；jar 放 `run/mods/`，贴图、声音、语言、物品模型从 jar 读。
- 排在后面、来不及就砍的三组（砍的顺序从后往前）：自然生成（Waddles 自己的群系修改器 `waddles:penguin_spawn`）、叫声、按名字换贴图（给生物起名；引擎现在没有命名牌，这一组要加原版物品 `name_tag`）。

不做（见 design.md 的 Non-Goals，实施时逐条记进 `debt.md`）：通用的 Goal 系统和 `targetSelector`；模组自己写的 Goal 类；属性修饰符和除最大生命、移动速度以外的属性；实体的战利品表；生物掉经验；实体的同步数据和模组自己的渲染状态字段；渲染层（`RenderLayer`）；原版那种圆影子；实体类型标签；把原有 23 种迁成模组。

## Capabilities

### New Capabilities

- `entity-types`：模组注册实体类型。全名、编号、属性、实体类（Goal 清单、食物、幼体、掉落、叫声）、刷怪蛋和物品页、存档里的名字、自然生成的登记、给生物起名；以及"不注册时原有生物不变"。
- `entity-rendering`：模组生物在客户端怎么画。模型层定义和烘焙、层和渲染器的登记、每帧的渲染状态和摆姿势、贴图从模组 jar 读；以及"没有模组登记时原有生物的画法不变"。
- `waddles`：试点模组 Waddles 0.15.0 的阿德利企鹅，逐项照 jar：类型和属性、Goal、喂食繁殖、刷怪蛋、掉落、模型、动作、贴图、叫声、自然生成、配置的默认值。

### Modified Capabilities

没有。冲刺里新接口只放进新的能力目录（`docs/冲刺.md` 临时例外第 6 条）；不改 `mod-events`、`mod-loading`、`mod-resources`、`content-registry`、`mod-attachments`、`block-behavior`、`mcwwindows`，也不改冲刺里别的变更新建的能力目录。

## Impact

- 代码（sim）：`crates/sim/src/mob/kind.rs`（`Kind` 改成编号）、新文件 `crates/sim/src/mob/types.rs`（类型表）和 `crates/sim/src/hooks/entity.rs`（`Registrar` 的新方法）、`crates/sim/src/hooks/mod.rs`（只加几行：字段、装表）、`crates/sim/src/mob/mod.rs`、`brain.rs`、`touch.rs`（4 处穷举 `match` 里的 2 处加兜底分支，逃跑和求偶的速度各改一行，刷怪蛋改成查表）、`crates/modapi/src/lib.rs`（末尾加导出）、`crates/modtest`（测试辅助）。
- 代码（client）：新文件 `crates/modapi/src/client/model.rs`、`crates/modapi/src/client/entity.rs`、`crates/client/src/modmobs.rs`；`crates/client/src/mobs.rs`（`Herd::load` 接上模组的模型和贴图，`frame` 里模组种类走另一条分支）、`crates/client/src/save.rs`（读到不认识的名字写警告）、`crates/client/src/interact.rs`（刷怪蛋查表，一行）、`crates/client/src/main.rs`（试玩视图）。
- 新 crate `mods/waddles`；`crates/modlist` 的 `ALL` 加一项；`tools/ci/test.ps1` 的本机清单加要读 Waddles jar 的测试。
- 行为：没有模组注册实体类型时，原有 23 种生物的数值、行为、自然生成、存档、画面逐项不变。装了 Waddles 以后多一种生物；自然生成那一组做了的话，寒冷气候带里会刷出企鹅，原有几种在那里的占比相应变小。
- 存档：格式不动。模组生物的种类写全名（`waddles:adelie_penguin`），原有 23 种照旧写短名。起名那一组做了的话，生物多一个可以没有的名字字段，旧存档照常能读。
- 和别的变更同时改的文件：`mod-interaction-events` 改 `crates/sim/src/mob/mod.rs`（生物死亡事件、拿走放回）、`crates/client/src/interact.rs`；`mod-client-render` 改 `crates/client/src/camera.rs`、删 `carry.rs`、在 `mobs.rs` 加"这一帧模组要画的动物"；`mod-client-ui` 加扩展槽和 `crates/modapi/src/client.rs`；`vanilla-parity` 改 `mods/incontrol`。处理办法见 design.md D15。
- 性能：`Kind::spec()` 多一次"是不是原有 23 种"的比较；画生物时每只多一次"是不是模组种类"的判断。冲刺里不按规格的线验收，收尾和记录对照一次（`docs/冲刺.md` 临时例外第 3 条）。
- 流程：照 `docs/冲刺.md`（不派审查子代理、自查一次；全量测试和端到端过了不等确认直接合回 main）。分给两个会话做：主会话做 sim 侧和收尾，帮手会话做客户端侧，分工见 tasks.md 开头。
