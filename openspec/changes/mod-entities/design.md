# Design

## Context

现状（对着 `origin/main` 008063f 的代码）：

- sim：`crates/sim/src/mob/kind.rs` 的 `Kind` 是 `#[repr(u8)]` 的枚举，23 个成员；`SPECS: [Spec; 23]` 按 `Kind as usize` 取。`Spec` 已经是一张数值表（存档名、尺寸、生命、速度，受惊、引诱、跟父母、闲逛的速度倍数，食物、叫声、一群几只）。行为是 `brain.rs` 的 `Mobs::think`：一条写死的优先级链（受惊逃 → 躲人 → 打架 → 求偶 → 跟着吃的 → 跟父母 → 吃草 → 闲逛 → 东张西望），读 `Spec` 的开关，另有约 40 处按种类的特判。没有 Goal 对象。
- 全仓库引用 `Kind::X` 约 280 处，绝大多数是带通配分支的 `match`、`matches!`、`==`。必须改的只有：4 个穷举 `match`（`kind.rs` 的 `is_last`、`mob/mod.rs` 的 `loot_table`、`client/src/mobs.rs` 的 `look` 和 `animate`）、2 处 `as usize`（`mob/mod.rs` 的 `count_alive`、`mods/incontrol/src/rules.rs` 的测试）、2 处 `use Kind::*`（`kind.rs`、`food/kc.rs`）、`mob/tests.rs` 的 `% 23`。
- 喂食、繁殖、刷怪蛋点在同类身上、幼体长大都在 `mob/touch.rs` 和 `brain.rs` 的 `mate`，照的就是 `Animal.mobInteract` 和 `BreedGoal`，按 `Spec.food` 判断，和种类无关。
- 存档：`crates/client/src/save.rs` 的 `MobData.kind` 是字符串，写 `spec().name`，读用 `Kind::named`；读不出来的被 `filter_map` 悄悄丢掉。
- 刷怪蛋：`client/src/interact.rs` 的 `release` 把物品名去掉 `_spawn_egg` 再 `Kind::named`；`touch.rs` 同样按名字。原有的蛋写在 `crates/world/src/extra.rs`，都在物品页 9（刷怪蛋页，`world/src/blocks.rs`）。模组物品的名字是全名（`Builder::item` 里 `name: id.as_str()`）。
- 注册表是全局的，一个进程装一次（`Built::install`）；测试二进制用 `modtest::install_mods` 装自己的模组，client 的测试用 `testkit::with_test_mods` 在子进程里装。
- 客户端：`crates/client/src/mobs.rs` 的 `Herd::load` 读编进程序的 `mobs.bin`（每个模型一副骨架和一串面，一个面 96 字节：4 个顶点，各是位置、UV、法线、骨头号）和 `mobs.png`（1024×512 的图集）；`frame` 里对每只生物 `look()` 选模型和皮、`animate()` 摆姿势，根矩阵照 `LivingEntityRenderer.submit`。`crates/gfx/src/mobs.rs` 是通用的骨骼实例绘制，图集尺寸在建渲染器时从 `MobModels` 取。`tools/生物导出/导出.py` 是把 `createBodyLayer` 的 Java 源码转成 `mobs.bin` 的离线脚本，方块转面的算法和原版 `ModelPart.Cube` 一致。
- 声音事件 `命名空间:事件名` 从模组 jar 的 `sounds.json` 读，已经能用（规格 `mod-resources`）。生物叫声是 `Spec.voice` 里的几个事件名。
- 引擎没有：群系（自然生成按五个气候带，`kind::locals`）、生物着火、生物溺水、生物掉经验、生物的名字（只有森罗酒馆效果用的 `GRUMM` 标志）、北极熊。命名牌物品也没有（`name_tag` 不在 `crates/world/src/extra.rs`，也不在编号快照 `crates/world/tests/data/names-v2.tsv` 里）；铁砧起的名字在 `Stack.title`（`sim::item::title_id`）。
- 扩展槽（`Registrar::ext`、`Hooks::ext`、`Registrar::mod_id`、`Registrar::error`）和 `crates/modapi/src/client.rs` 是 `mod-client-ui` 加的（它的 design.md D1），写本文时还没合回 main。

对照的原件：

- Waddles 0.15.0 的 jar（`run/mods/Waddles-neoforge-26.3-0.15.0.jar`，SHA-256 `fae271009ded5d1729cba2f01a4c6b7d7cf924ac0d3b9496337c57c1d96ccc3b`）。规格 `waddles` 里的每个数值都是从字节码（`javap -c -p -constants`）和 jar 里的数据文件读出来的。
- 原版 26.3（`reference/原版源码-26.3`）：`world/entity/EntityType.java`、`animal/Animal.java`、`AgeableMob.java`、`ai/goal/*.java`、`ai/attributes/Attributes.java`、`item/SpawnEggItem.java`、`item/NameTagItem.java`、`client/model/geom/**`、`client/model/BabyModelTransform.java`、`client/renderer/entity/LivingEntityRenderer.java`、`AgeableMobRenderer.java`、`MobRenderer.java`、`EntityRenderers.java`、`util/Mth.java`。
- NeoForge 26.3（`reference/NeoForge-26.3`）：`event/entity/EntityAttributeCreationEvent.java`、`RegisterSpawnPlacementsEvent.java`、`event/BuildCreativeModeTabContentsEvent.java`、`client/event/EntityRenderersEvent.java`、`client/ClientHooks.java`（`registerLayerDefinition`）、`common/world/BiomeModifier.java`、`MobSpawnSettingsBuilder.java`。

## Goals / Non-Goals

**Goals:**

- 模组能注册一种动物：类型、属性、Goal 清单、食物、刷怪蛋；客户端能登记它的模型层、渲染器和每帧的姿势；贴图、声音从模组 jar 读。
- 接口的名字和语义照 26.3 的原版类和 NeoForge 事件，以后兼容桥对得上。
- 试点 Waddles 的企鹅在游戏里：创造模式物品页里有蛋，用蛋生成，会走、会看人、被打会逃、拿鳕鱼鲑鱼能引着走和繁殖、有幼体、会死，模型、贴图、走路的摆动是对的。
- 没有模组注册时，原有 23 种的一切不变；存档格式不动。

**Non-Goals**（实施时逐条抄进 `debt.md`）：

1. 通用的 Goal 系统（`GoalSelector`、互斥标志、`canContinueToUse`、`targetSelector`）。Goal 只是登记的数据，引擎换算成现有开关。
2. 模组自己写的 Goal 类。只支持一种变形：`PanicGoal` 的子类改写 `canUse`（带条件的逃跑）。
3. `AvoidEntityGoal`、`MeleeAttackGoal` 等清单以外的 Goal：登记得上，写警告，不起作用。
4. `LookAtPlayerGoal`、`RandomLookAroundGoal`、`FloatGoal` 的参数：引擎里这三样是所有动物固定有的（6 格、每刻 2%），登记的参数不生效，不登记也照样有。
5. 优先级：实际先后由 `brain.rs` 的链决定。登记的优先级只用来在几条 `PanicGoal` 之间排先后。
6. `TemptGoal` 的物品和 `isFood` 分开：引擎只有一份 `Spec.food`，两边不一样的模组现在表达不了（注册时报错）。`TemptGoal` 的"会被吓跑"不支持。只看主手，不看副手（引擎现状）。
7. 属性：只有最大生命和移动速度起作用；跟随范围、引诱范围登记了不用（引诱范围引擎固定 10 格，正好等于默认值）。属性修饰符、`EntityAttributeModificationEvent`、`SCALE` 属性没有。
8. `EntityType.Builder` 的眼高、追踪范围、更新间隔、`canSpawnFarFromPlayer`、`fireImmune` 等：登记了存着，引擎不用（眼睛的高度引擎按身高的 0.85 算）。
9. 实体的战利品表（`data/<ns>/loot_table/entities/`）。试点不掉东西，用不上。
10. 生物掉经验（引擎里所有生物都不掉；Waddles 的 `dropExp` 默认是，所以这是和原模组不一样的地方）。
11. 着火、溺水、`can_breathe_under_water` 这类实体类型标签。
12. 实体的同步数据（`SynchedEntityData`）、模组自己的实体字段、模组自己的渲染状态字段（`createRenderState`、`extractRenderState`）。渲染状态是固定的一份，名字由引擎填。
13. 渲染层（`RenderLayer`）、`EntityRenderersEvent.AddLayers`、原版的圆影子（`shadowRadius` 登记了不用，引擎用阴影贴图）、名字牌的悬浮文字。
14. 贴图的懒加载和资源包覆盖：渲染器要先声明用到的贴图，加载时一次读进图集。
15. 模组类型用不上的原有特性：驯服、坐下、拴绳以外的特殊交互、吃草、下蛋、打猎、多种花色。模组类型的 `Spec` 里这些开关都是关的。
16. 自然生成：`#c:is_forest`、`#c:is_mountain` 这些引擎分不出的群系标签；`neoforge:add_spawns` 等 NeoForge 自带的修改器类型；刷怪笼、`/summon`；生成位置的高度图类型和 `Operation.OR`/`REPLACE`。
17. 叫声的间隔照原版（`getAmbientSoundInterval`）：引擎用自己的间隔。字幕。
18. 发射器发射刷怪蛋；刷怪蛋给刷怪笼换种类。
19. 把原有 23 种迁成模组；把 `look()`、`animate()` 换成渲染器接口。
20. 冲刺里欠的：性能验收、审查子代理的统一审查和源码对照。

## Decisions

### D1 `Kind` 改成编号，名字留成关联常量

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Kind(u16);

#[allow(non_upper_case_globals)]
impl Kind {
    pub const Cow: Kind = Kind(0);
    // … 到 Scarecrow = Kind(22)，顺序和现在的枚举一样
    pub const fn index(self) -> usize { self.0 as usize }
    pub fn count() -> usize;            // 23 + 装进来的模组类型数
    pub fn all() -> impl Iterator<Item = Kind>;
    pub fn is_builtin(self) -> bool { self.0 < 23 }
}
```

- `Kind::Cow` 在表达式和模式里都照旧能写（派生了 `PartialEq + Eq` 的常量可以当模式），别的会话新写的代码合进来不用改。
- `kind::ALL: [Kind; 23]` 留着，含义是"原有的 23 种"；要遍历全部种类的地方用 `Kind::all()`。
- `Kind::spec()`：编号小于 23 取 `SPECS`，否则取模组类型表（D2）。原有种类只多一次比较。
- 不能 `use Kind::*` 了（关联常量不能整体导入）。`kind.rs` 里加一个 `pub mod names`，里面是同名的模块级常量（`pub const Cow: Kind = Kind::Cow;` …），`kind.rs` 和 `food/kc.rs` 改成 `use …::names::*`。**注意**：裸名字出现在模式里而常量不在作用域时，Rust 会把它当成新绑定（匹配一切），只给警告。改完以后要搜编译输出里的 `unreachable pattern` 和 `unused variable`，确认一条都没有新增。
- 4 个穷举 `match`：`is_last` 连同它的编译期断言删掉，换成"`ALL[i].index() == i`"的编译期断言；`loot_table`、`look`、`animate` 加通配分支，走模组类型的路（D8、D10）。
- `as usize` 换成 `.index()`；计数表的长度从 `ALL.len()` 换成 `Kind::count()`。
- 这是一个不改行为的重构，单独一组、单独提交（tasks 第 2 组），现有测试原样通过就是验证。

没选的做法：留着枚举、加一个 `Mod(u16)` 成员。改动更少，穷举检查也留着；但计划第 10 节的终态是原有种类逐个迁成模组，到时候要的就是纯编号，现在加成员以后还得再改一次。

### D2 类型表：和方块注册表一样，全局装一次

- 新文件 `crates/sim/src/mob/types.rs`：`EntityType { id: Identifier, kind: Kind, spec: &'static Spec, class: EntityClass, builder: EntityTypeBuilder, egg: Option<BlockId>, … }` 和全局表 `OnceLock<Box<[EntityType]>>`。`Spec` 在装表时 `Box::leak` 成 `'static`（一个进程只装一次）；`Spec.name` 填类型的全名，所以存档、`Kind::named`、InControl 规则里的 `mob`（它只去掉 `minecraft:` 前缀再比名字）都不用另改。
- `Registrar` 加一个字段攒这次初始化注册的类型；`Built` 带上它；`Built::install` 里和方块注册表一起装（已经装过时照现有的"冻结"报错）。`crates/sim/src/hooks/mod.rs` 只加这几行，`Registrar` 的新方法写在新文件 `crates/sim/src/hooks/entity.rs` 的 `impl Registrar<'_>` 里（子模块能访问父模块的私有字段）。
- 编号：`build_all` 时按注册先后从 23 往上排。全局表已经装过以后再建事件总线（测试里 `Game::new` 用 `build`）时，按全名到全局表里找编号；找不到的给一个不能用来生成的临时编号，只为了把重名、缺属性这些错误查出来。
- 检查在 `build` 结束时做，错误进现有的 `errors`：全名重复、路径不合法、没登记属性、属性登记两次、`TemptGoal` 的物品和食物不一致、物品页名不认识。

### D3 sim 侧的注册接口

类型都放 `types.rs`，从 `modapi` 末尾导出。名字照原件，写法换成 Rust 的建造者：

```rust
// EntityType.Builder.of(AdeliePenguinEntity::new, MobCategory.CREATURE).sized(0.4, 0.95)…build(key)
let penguin: EntityKey = r.entity_type(
    "adelie_penguin",
    EntityTypeBuilder::of(class, MobCategory::Creature)
        .sized(0.4, 0.95).eye_height(0.9).client_tracking_range(64).update_interval(1).can_spawn_far_from_player(),
);
// EntityAttributeCreationEvent.put(type, AdeliePenguinEntity.createAttributes().build())
r.entity_attributes(penguin, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0).add(Attribute::MovementSpeed, 0.16));
// ITEMS.registerItem(name + "_spawn_egg", p -> new SpawnEggItem(p.spawnEgg(type)))
let egg: ItemKey = r.spawn_egg_item("adelie_penguin_spawn_egg", ItemProps::of(), penguin);
// BuildCreativeModeTabContentsEvent：getTabKey() == SPAWN_EGGS 时 accept
r.creative_tab_accept("minecraft:spawn_eggs", egg);
```

实体类（Java 里继承 `Animal` 的那个类）是一份数据：

```rust
let class = EntityClass::animal()
    .goal(0, Goal::Float)
    .goal(1, Goal::Panic { speed: 2.0, when: Some(|m| m.is_baby() || m.is_on_fire()) })   // EntityAIExtinguishFire
    .goal(2, Goal::Panic { speed: 1.5, when: None })
    .goal(3, Goal::Breed { speed: 0.8 })
    .goal(4, Goal::AvoidEntity { avoid: "minecraft:polar_bear", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
    .goal(5, Goal::Tempt { speed: 1.0, items: &["minecraft:cod", "minecraft:salmon"], can_scare: false })
    .goal(6, Goal::FollowParent { speed: 1.1 })
    .goal(7, Goal::RandomStroll { speed: 1.0 })
    .goal(8, Goal::LookAtPlayer { distance: 6.0 })
    .goal(10, Goal::RandomLookAround)
    .food(&["minecraft:cod", "minecraft:salmon"])          // isFood
    .baby_dimensions(0.5, 0.5)                               // getDefaultDimensions：scale(0.5).withEyeHeight(0.5)
    .should_drop_loot(false)                                  // shouldDropLoot
    .sounds(Sounds { ambient: …, baby_ambient: …, hurt: …, death: … });   // 第 12 组
```

- `when` 是 `fn(&MobView) -> bool`，`MobView` 只读：`is_baby()`、`is_on_fire()`（永远是 false，引擎的生物不着火）、`health()`。
- `EntityKey { id: Identifier, kind: Kind }`，注册失败时返回一个不能用的键（照 `BlockKey::NONE` 的做法）。
- `MobCategory` 把原版的 8 个值都列出来，引擎现在只把它存着。

### D4 Goal 怎么换算

注册时把 Goal 清单换算进这个类型的 `Spec` 和类型表，`brain.rs` 的链不动，只改两处取速度的地方：

| 登记的 | 换算成 | `brain.rs` 里对应的 |
|---|---|---|
| `Panic { speed, when: None }` | `Spec.panic = speed` | 受惊逃的速度（现有） |
| `Panic { speed, when: Some(f) }` | 类型表里的"带条件的逃跑"列表，按优先级排 | 受惊逃取速度时先看这个列表，第一个条件成立的用它的速度；没有成立的用 `Spec.panic`。原有种类这个列表是空的，走原来的 `spec.panic.max(1.2)` |
| `Breed { speed }` | `Spec.mate = speed`（新字段，`BASE` 里是 1.0） | `mate()` 里走向配偶的 `self.go(.., 1.0, ..)` 改成读它 |
| `Tempt { speed, items, .. }` | `Spec.tempt = speed`，物品进 `Spec.food` | 跟着吃的（现有） |
| `FollowParent { speed }` | `Spec.parent = speed` | 跟父母（现有） |
| `RandomStroll { speed }` | `Spec.stroll = speed` | 闲逛（现有） |
| `Float`、`LookAtPlayer`、`RandomLookAround` | 不换算 | 引擎固定有 |
| 别的 | 启动时一条警告 | 没有 |

- 模组类型 `Spec` 的其余开关：`damage`、`chase` 是 0（不还手），`shy`、`prey`、`graze`、`egg` 都关，`variants` 1，`safe_fall` 3.0，`step` 0.6，`herd` 取自然生成登记的一群几只（没登记是 1～1）。
- 为了让场景测试看得见，`Mob` 加两个只读方法 `doing() -> Act`、`pace() -> f32`（字段本身不公开）。
- 原版里这几条的先后是 逃(1、2) → 繁殖(3) → 躲北极熊(4) → 引诱(5) → 跟父母(6) → 闲逛(7) → 看(8、10)，和引擎的链正好同序，所以企鹅的表现对得上；别的模组顺序不同时以引擎的链为准（Non-Goals 5）。
- 和原版的类在细节上的差别不在这里对齐（原有 23 种也一样）：受惊的时长（引擎固定 100 刻，原版是到跑到随机点为止）、逃跑找点的范围、`BreedGoal` 找伴的 8 格。

### D5 喂食、繁殖、幼体

- 不写新逻辑：`EntityClass.food` 进 `Spec.food`，`touch.rs` 和 `mate()` 现有的路对模组类型原样生效（进入求偶 600 刻、凑一起 60 刻、幼体 −24000、双亲 6000、喂幼体少一成）。物品名在装表时解析成引擎的物品名（原版物品是短名）；解析不到的启动失败，报错里有物品名。
- `Mob::scale()` 现在是"幼体 0.5"，改成读类型的幼体倍数（原有种类还是 0.5）。
- `touch.rs` 里对模组类型要绕开的只有 `kind.farm()`、`kind.pet()` 这类按种类的判断，它们对模组类型都返回 false，不用改。

### D6 刷怪蛋和物品页

- `spawn_egg_item` 注册一个普通物品，同时把（物品编号 → 种类）记进类型表。`Kind::of_spawn_egg(物品名) -> Option<Kind>`：先查这张表，查不到再走原来的"去掉 `_spawn_egg` 按名字找"。`interact.rs` 的 `release` 和 `touch.rs` 的那一行各换成调它。原有的蛋走的还是名字那条路，结果不变。
- `creative_tab_accept(页名, 物品)`：只认 `minecraft:spawn_eggs`（引擎的物品页 9），在 `world::blocks::Builder` 上加一个"往已有的页末尾加物品"的方法。别的页名报错。原版其余 9 页的名字和下标的对应没有核实过，这次不接。

### D7 存档

- 写：不用改（`spec().name` 已经是全名）。
- 读：`MobData::back` 返回 `None` 的原因如果是名字没注册，先按名字计数，整批读完以后每个名字写一条警告（名字、几只）。别的不动。
- 起名那一组（D12）给 `MobData` 加 `name: Option<String>`，带 `#[serde(default, skip_serializing_if = "Option::is_none")]`：没名字的不多写，旧存档能读。

### D8 掉落

- `loot_table` 的通配分支：模组类型只走"缰绳、鞍照掉"那一段，然后返回。`should_drop_loot(true)` 的类型启动时写警告（Non-Goals 9）。
- `loot()` 里屠宰刀、农夫乐事那几段都是按原有种类 `match` 的，对模组类型不起作用。生物掉落事件的触发位置不动。

### D9 客户端侧的接口

放两个新文件，`crates/modapi/src/client.rs` 里各加一行 `pub mod`：

- `crates/modapi/src/client/model.rs`：`MeshDefinition`、`PartDefinition`、`CubeListBuilder`、`PartPose`、`LayerDefinition`、`MeshTransformer`（trait）、`BabyModelTransform`、`ModelLayerLocation`、`ModelPart`（烘焙结果：`x y z x_rot y_rot z_rot x_scale y_scale z_scale visible`、`get_child`、`reset_pose`）、`mth_cos`/`mth_sin`（原版 `Mth` 的 65536 项查表）。纯逻辑，不碰显卡。`LayerDefinition::bake()` 给出零件树和面（面的字节格式就是 `mobs.bin` 的那种，骨头号是零件的深度优先序号，0 是根）。
- `crates/modapi/src/client/entity.rs`：

```rust
pub struct LivingEntityRenderState {          // 照 LivingEntityRenderState / EntityRenderState 里试点用到的字段
    pub entity_type: Identifier, pub age_in_ticks: f32,
    pub body_rot: f32, pub y_rot: f32, pub x_rot: f32,
    pub walk_animation_pos: f32, pub walk_animation_speed: f32,
    pub is_baby: bool, pub scale: f32, pub age_scale: f32,
    pub death_time: f32, pub has_red_overlay: bool, pub is_in_water: bool,
    pub custom_name: Option<String>,          // 原模组是在自己的 extractRenderState 里取 entity.getCustomName()
}
pub trait EntityModel: Send + 'static {       // EntityModel<S>
    fn root(&self) -> &ModelPart;
    fn root_mut(&mut self) -> &mut ModelPart;
    fn setup_anim(&mut self, state: &LivingEntityRenderState);   // 调之前引擎已经 reset_pose
}
pub trait EntityRenderer: Send + 'static {
    fn textures(&self) -> Vec<Identifier>;                                        // 要先声明（Non-Goals 14）
    fn get_texture_location(&self, state: &LivingEntityRenderState) -> Identifier;
    fn model(&mut self, state: &LivingEntityRenderState) -> &mut dyn EntityModel;  // AgeableMobRenderer：幼体给 baby
    fn shadow_radius(&self) -> f32;
}
pub struct AgeableMobRenderer<M: EntityModel> { /* adult, baby, shadow, 两个闭包 */ }
pub struct EntityRendererContext<'a> { /* bake_layer(&ModelLayerLocation) -> Result<ModelPart, String> */ }
pub trait EntityRenderersRegistrar {          // 给 Registrar 实现，数据放扩展槽里的 EntityRenderContent
    fn register_layer_definition(&mut self, at: ModelLayerLocation, f: fn() -> LayerDefinition);
    fn register_entity_renderer(&mut self, ty: EntityKey, f: fn(&mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String>);
}
```

- 渲染器由客户端在 `Herd::load` 时用登记的建法造出来，归 `Herd` 所有（所以 `setup_anim` 能拿 `&mut`）；`Hooks` 里存的只是建法（函数指针），在 `Arc` 里共享没有问题。
- 层和渲染器重复登记：后一次盖掉前一次（NeoForge 的 `layerDefinitions.put`、原版的 `PROVIDERS.put` 就是这样）。
- 扩展槽用自己的类型 `EntityRenderContent`，不动 `mod-client-ui` 的 `ClientContent`。

### D10 烘焙结果怎么接进 `mobs.rs`

新文件 `crates/client/src/modmobs.rs`，`mobs.rs` 里只加调用：

- `Herd::load` 多一个参数（`Option<&EntityRenderContent>`，两个调用点从 `hooks::shared().ext()` 取）。有内容时，在内置模型和图集读完以后：
  1. 每个登记的层 `bake()`，面接在顶点数组后面，记下 `first_quad`、`quads` 和零件数。零件数加根超过 `MAX_JOINTS`（40）报错。
  2. 每个渲染器：造出来（要的层没登记就报错，报错带层名和类型全名），收它声明的贴图，从 `modjar` 读 `assets/<ns>/<路径>` 解码，贴到图集下面（图集宽不变、往下长，每张贴图一个矩形；`gfx` 建渲染器时才取图集尺寸，所以不用改 `gfx`）。读不到的写警告，用 16×16 的紫黑格子（所有读不到的共用一块）。
  3. 记下（种类 → 渲染器、每个层的面范围、每张贴图在图集里的位置）。
- `Herd::frame` 的循环里，`look()` 之前加一句：这只的种类是模组类型就走 `modmobs`，否则原样往下。模组那条路：填渲染状态 → `renderer.model(&state)` → 根 `reset_pose()` → `setup_anim` → 按深度优先把每个零件的矩阵（平移 ÷16、`EulerRot::ZYX`、缩放，乘上父零件的）写进 `out.bones` → 根矩阵和实例照现有代码拼（缩放用 `state.scale`，就是 1；不乘原有生物那套"幼体 0.5"，幼体靠幼体的层）→ 进这个层自己的桶。视锥剔除、距离、光照、受伤变红、死亡侧倒都用循环里现有的代码。
- 玩家抱着的生物（`held`）走的是同一个循环，模组生物被抱起来也画得出。`mod-client-render` 要在这个循环里加"模组要画的动物"，两边的改动在不同的行。
- 渲染状态：`body_rot`、`y_rot`、`x_rot`、走路的位置和幅度的算法照抄 `animate()` 开头那几行（它们本来就是照 `extractRenderState` 写的），头的左右角不夹到 ±85（那是内置模型的做法；头转多远由 sim 的 `face()` 限制在 ±75）。`age_in_ticks` 用 `Herd.clock`，`death_time` 用 `m.death + pt`。
- 没有渲染器的模组类型：加载时写一条警告，`frame` 里跳过。
- `client/src/mobs.rs` 的测试 `every_look_exists` 只遍历原有 23 种（`kind::ALL`），不用改。

### D11 自然生成（第 11 组，可砍）

- `Registrar::biome_modifier_serializer(路径, 解析函数)`：解析函数拿到 json 和一个 `BiomeLookup`（"这个气候带在不在某个群系标签或标签引用里"），对每个气候带回答要加的 `SpawnerData { ty: EntityKey, weight, min_count, max_count }` 列表。照 `PenguinBiomeModifier.modify`：`Phase.ADD` 时，包含里有、排除里没有，就 `addSpawn`。
- 引擎在 `build_all` 里读 `modjar::get().data_files("neoforge/biome_modifier")`，按 `type` 分发；群系标签文件读 `data_files("tags/worldgen/biome")`，`#` 开头的引用递归展开，最后落到"气候带带的标签"（规格里那张表）上。
- 结果是一张装进全局的表：五个气候带各一份"原有名单 + 追加项"。`kind::locals` 在这张表存在时返回它，不存在时返回原来的静态切片。一群几只进这个类型的 `Spec.herd`。
- `Registrar::spawn_placement(类型, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, 规则, Operation::And)`：规则是 `fn(&SpawnCtx) -> bool`，`SpawnCtx` 给"脚下的方块在不在某个方块标签里"和"这一格的亮度"（`View::light` 的天空光、方块光取大的）。`Mobs::group` 里，现有的落脚检查通过以后、触发生成事件之前调它。放置类型和高度图只存着（Non-Goals 16）。
- 装了登记自然生成的模组以后，那个气候带的权重总和变了，原有几种在那里的占比相应变小，这是加生成项本来的效果。

### D12 叫声（第 12 组）、起名（第 13 组），都可砍

- 叫声：`Sounds` 的四个事件名进 `Spec.voice`（`Voice` 加一个 `baby_idle` 字段，空串表示和成体一样；`brain.rs` 取平常叫声的那个 `match` 的通配分支里，幼体且 `baby_idle` 非空时用它）。音量 1.0，脚步声没有。没砍这一组之前，模组类型的 `Voice` 全是空串（不出声）。
- 起名要先有命名牌这个物品：`crates/world/src/extra.rs` 的 `ITEMS` 末尾加一行 `("name_tag", 64, 5, "", "")`（原版的物品，图标和名字用原版 jar 里的；第 5 页是工具页，原版 `CreativeModeTabs` 里它和拴绳、鞍同在 `toolsAndUtilities`）。原有物品的编号不变；编号快照 `names-v2.tsv` 末尾补上它这一行（旧行一行不动，这是给新物品补快照，不是改断言）。模组物品的编号排在它后面会不会挪、存档里物品是不是按名字存，13.1 先查清，会坏旧存档就砍掉这一组。
- 起名：`Mob` 加 `name: Option<Box<str>>`；`touch.rs` 的 `interact` 开头加命名牌（照 `NameTagItem.interactLivingEntity`：手里是 `name_tag` 且 `Stack.title != 0`，设名字、置 `KEEP`、返回 `Used::Spend`）。`interact` 现在只拿到物品名，要多传一个 `title`（调用方在 `client/src/interact.rs`，那里有整叠物品）。存档见 D7。渲染状态的 `custom_name` 从它来；这一组没做时永远是 `None`。原模组用的是 `Component.getString()`，这里就是那段文字。

### D13 试点 Waddles（`mods/waddles`）

| jar 里的类 | 移植到 | 说明 |
|---|---|---|
| `Waddles`、`Waddles$Events`、`CommonClass`、`PenguinRegistry` | `src/lib.rs`、`src/entity.rs` | 注册类型、属性、刷怪蛋、物品页、生成位置规则、群系修改器类型 |
| `AdeliePenguinEntity`、`AdeliePenguinEntity$EntityAIExtinguishFire` | `src/entity.rs` | Goal 清单、食物、幼体尺寸、掉落、叫声、`canPenguinSpawn` |
| `WaddlesSounds`、`WaddlesTags`、`ConfigurationHandler` | `src/entity.rs` 里的常量 | 配置取默认值：`DROP_FISH = false`、`DROP_EXP = true`、`DARKOSTO_DEFAULT = false` |
| `PenguinSpawn`、`PenguinSpawn$PenguinBiomeModifier` | `src/spawn.rs` | 第 11 组 |
| `ClientHandler`、`ClientHelper` | `src/client.rs` | 两个层、一个渲染器 |
| `PenguinModel` | `src/client.rs` | `create_body_layer`、`BABY_TRANSFORMER`、`setup_anim` |
| `PenguinRenderer`、`PenguinRenderState` | `src/client.rs` | `AgeableMobRenderer`、按名字选贴图；`rotation_flipper` 是常量 0 |
| `com.girafi.waddles.registration.*` | 不移植 | 多加载器的注册辅助，效果等同 `DeferredRegister` |

- 每个文件头写明照抄自哪个类、改了什么（`CLAUDE.md`「参考代码」）。
- 照搬的 bug 和失效的地方，代码里写注释、不修：
  - `moveFlipper` 构造时是 false，全 jar 没有别处写它；`aiStep` 里还把 `getX()` 和 `zo` 比（应该是 `xo`）。结果 `rotationFlipper` 永远是 0，鳍不拍动。
  - 战利品表放在 `loot_tables/`（复数），26.3 读 `loot_table/`，读不到；而且 `shouldDropLoot` 默认返回 false。两头都是不掉。
  - `CommonClass.DEFAULT_DISPENSE_BEHAVIOR`（发射器发射刷怪蛋）jar 里没有别的类引用它，不移植（这一条是试点调查报告里的结论，本次没有重新核对；它对展示没有影响）。
- 模组列表：`crates/modlist` 的 `ALL` 末尾加 `&waddles::MOD`，没有依赖。
- jar：`run/mods/` 和 `rust-mc-wt\jars\` 里已经有；`tools/ci/test.ps1` 的本机清单加上要读它的测试。

### D14 测试手段

- sim 侧的场景（规格 `entity-types`）放 `crates/sim/tests/`，每个文件是一个测试二进制，在文件里定义自己的测试模组 `rmc_test_e` 和它的几个测试类型，开头用 `modtest::install_test_mods_with(&[&TEST_E])`（新加：装 `TEST_A`、`TEST_B` 和给的模组，一个进程第一个调用的说了算，之后 `install_test_mods()` 什么也不做）装一次。启动失败的场景用 `sim::hooks::build_all` 建另一份模组列表，不装。
  - 「不注册时原有生物不变」要一个没装任何实体类型的进程，单独一个文件 `scenario_entity_types_builtin.rs`。
  - 按需求分文件，子代理才能并行写：`scenario_entity_types.rs`（注册、属性）、`scenario_entity_goals.rs`（Goal、喂食繁殖、掉落）、`scenario_entity_spawns.rs`（自然生成）、`scenario_entity_sounds.rs`（叫声）。
- 要客户端的（刷怪蛋的使用、物品页、存档、起名，`entity-rendering` 除模型层定义以外的全部）放 client 的 `#[cfg(test)]` 模块：`scenario_entity_types`（刷怪蛋、物品页、存档）、`scenario_entity_names`（起名，第 13 组）、`scenario_entity_rendering`（登记、贴图、原有画法不变）、`scenario_entity_pose`（渲染状态和摆姿势）、`scenario_waddles`。`testkit::with_test_mods` 推广出一个带模组列表的版本 `with_mods(test, mods, body)`，在子进程里装给定的模组。测试 jar（贴图、群系修改器文件）在 `rmc-test-` 开头的临时目录里用 `zip` 现场拼。`Herd::load` 不碰显卡，CI 上能跑。
- 模型层定义的纯逻辑放 `crates/modapi/tests/scenario_entity_rendering.rs`。
- Waddles：`mods/waddles/tests/scenario_waddles.rs`（sim 侧，装 `[waddles::MOD]`，不读 jar）、`scenario_waddles_model.rs`（模型和动作，纯逻辑）、`jar_waddles.rs`（语言、物品模型、自然生成名单，要读 jar，进本机清单；jar 不在时测试失败，不许悄悄跳过）；可砍的三组各有自己的文件，砍组时整个文件不写：`scenario_waddles_spawn.rs`（第 11 组）、`scenario_waddles_sounds.rs`（第 12 组；"四个声音都解得出来"要 `audio`，放 `crates/audio/tests/jar_waddles_sounds.rs`，进本机清单）、`scenario_waddles_names.rs`（第 13 组）；要 `Herd` 或真实右键的放 client 的 `scenario_waddles`（读 jar 的场景同样进本机清单）；"在模组列表里"加进 `crates/modlist/tests/scenario_mod_loading.rs`（只加测试，不改那份现行规格）。
- 端到端（release 客户端 `--offscreen --preset 上次`）：
  - `--ui-test entities:show`：一排按住不动的企鹅——成体站着、幼体站着、成体走到一半（幅度 0.8）、幼体走到一半、成体头扭向一边、成体正在倒下。看模型、贴图、摆动。
  - `--ui-test entities-play:egg`：创造模式，开物品栏翻到刷怪蛋页截图，再拿蛋对着地面真实右键放一只。
  - `--ui-test entities-play:tempt`：拿鳕鱼，企鹅跟过来；喂两只，等小企鹅出生。
  - `--ui-test entities-play:hit`：打一下看它逃，打死看它倒下、什么都不掉。
  - 起名那一组做了的话加 `entities-play:name`：发一个改名为 `joshie` 的命名牌，右键企鹅，截图里贴图换了。

### D15 和别的变更同时改的文件

| 文件 | 谁还会改 | 本变更怎么改 |
|---|---|---|
| `crates/sim/src/mob/mod.rs` | `mod-interaction-events`（生物死亡事件、`RemoveMob`/`AddMob`、带 `Mob` 的命令） | D1 的 `as usize` 一处、`loot_table` 加通配分支、`Mob` 末尾加方法和（第 13 组）一个字段、`group` 里一处调用。它按字段构造或整个比较 `Mob` 的地方，在第 13 组加字段时要搜一遍 |
| `crates/client/src/interact.rs` | `mod-interaction-events`、`mod-client-ui` | `release` 里一行换成 `Kind::of_spawn_egg`；第 13 组给 `interact` 多传一个参数 |
| `crates/client/src/mobs.rs` | `mod-client-render`（这一帧模组要画的动物） | `Herd::load` 的参数和末尾一个调用、`frame` 循环里一个分支 |
| `crates/client/src/camera.rs`、`carry.rs` | `mod-client-render`（改 `camera.rs`、删 `carry.rs`） | 不碰。抱着的生物经 `Herd::frame` 的 `held` 参数进来，那条路不变 |
| `crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modapi/src/client.rs`、`crates/modlist`、根 `Cargo.toml`、`tools/ci/test.ps1`、`crates/client/src/main.rs` | 所有冲刺变更 | 只在末尾加，新代码放新文件（`docs/冲刺.md`） |
| `mods/incontrol` | `vanilla-parity` | 只改测试里的一处 `Kind::Cow as usize` 和 `kind::ALL.len()`（D1），规则逻辑不碰 |
| `crates/modtest/src/lib.rs` | 几个变更都加辅助 | 末尾加 `install_test_mods_with`，`install_test_mods` 改成调它 |

`mod-interaction-events` 新加的代码里凡是写 `Kind::X` 的，D1 以后照样能编；它如果新写了穷举 `Kind` 的 `match` 或 `kind as usize`，后合回的一方在 merge 时按 D1 改。每组开始前照 `docs/冲刺.md` 合 `origin/main`，冲突当场解。

扩展槽：实施时 `mod-client-ui` 多半已经合回 main。没合回的话见 tasks.md 1.7 的写法：先合它的分支；分支上也还没有，主会话先做不用它的第 2 组；到第 3 组开始时还没有，照它 design.md D1 的签名自己加那四个方法（单独提交，以后合并时两边留一份）。

### D16 两个会话怎么分

- 主会话在 `rust-mc-wt\entities`、分支 `change/mod-entities`：第 1～5 组、第 9～13 组和收尾（第 14 组）。
- 帮手会话在 `rust-mc-wt\entities-client`、分支 `change/mod-entities-client`：第 6、7、8 组。分支从第 3 组的提交开出（那个提交里两侧的接口定义、`mods/waddles` 的骨架都写全了，函数体 `todo!()`）。
- 两边写的文件不重叠：帮手只写 `crates/modapi/src/client/model.rs`、`client/entity.rs` 的函数体、`crates/client/src/modmobs.rs`、`mobs.rs` 里 D10 的那几行、`mods/waddles/src/client.rs` 和它自己的测试文件；主会话在第 10 组把帮手分支合进来之前不碰这些。帮手不碰 `main.rs`（试玩视图都在第 10 组）。
- 第 8 组要一个真的注册得上的模组类型，要等主会话第 4 组的提交：帮手做第 8 组之前把 `change/mod-entities` 合进自己的分支。
- 企鹅整只接通（模组列表里加 `waddles`、要客户端的企鹅场景、试玩视图）在第 10 组，由主会话在合进帮手分支以后做。
- 帮手没开的时候，主会话按 1～14 的顺序自己做完全部。

### D17 来不及时怎么砍

- 可砍的只有第 11、12、13 组，从后往前砍：先砍 13（按名字换贴图），再砍 12（叫声），最后砍 11（自然生成）。2026-12-25 14:00 还没开始的可砍组整组砍。
- 砍掉一组：它在规格里对应的需求整条拿掉（单独提交），记进 `debt.md`，和冲刺里别的变更砍组的做法一样（`docs/冲刺.md` 临时例外第 1 条）。对应关系：第 11 组 = `entity-types`「自然生成的登记」+ `waddles`「自然生成」；第 12 组 = `entity-types`「叫声」+ `waddles`「叫声」；第 13 组 = `entity-types`「给生物起名」+ `waddles`「按名字换贴图」。
- 砍掉第 13 组时，`PenguinRenderer` 里按名字选贴图的代码照样留着（它是第 7 组照字节码移植的），只是名字永远没有。
- 第 2～10 组和收尾不砍。2026-12-25 22:00（收口）还没进收尾，停下报告用户。

## Risks / Trade-offs

- [`Kind` 的重构碰 280 处引用] → 绝大多数不用改；必须改的十来处靠编译错误找全；裸名字变绑定的坑靠搜警告（D1）；单独一组，现有测试全过才往下走。
- [寒冷带的地表有多少是草方块没实测：地表按地表覆盖分类铺（`crates/earth/src/lib.rs` 的 `surface`），覆盖是冰雪（70）或没有数据的铺雪块（`terrain_gen.rs` 里 `Surface::Snow` 是 `snow_block`），其余多数铺草；企鹅的位置规则只认草方块，全是雪块的地方一只都刷不出来] → 第 11 组开始前先在寒冷带取点实测地表方块；全是雪块就砍掉这一组（照原模组的规则本来就刷不出，做了展示也看不到），在收尾说明里写明。
- [模组贴图把图集往下加长，图集高度不再是 512] → `gfx` 按 `MobModels` 的尺寸建贴图和算 UV，原有皮的像素坐标不变；规格里有"原有皮位置不变"的场景守着。
- [每只生物每帧多一次"是不是模组种类"的判断，`Kind::spec()` 多一次比较] → 收尾和记录对照一次，慢到 1.5 倍以上才处理。
- [扩展槽还没合回 main] → 只有客户端侧用它；见 D15 末尾。
- [场景多（三份规格 121 个），测试量大] → 按文件拆给多个子代理并行写（D14）；Goal 和喂食的场景守的大多是引擎现有行为，接口一通就过。
- [帮手分支和主分支都要改 `mods/waddles`] → 骨架在第 3 组建好，两边各写各的文件（D16）。
- [时间不够] → D17。

## Migration Plan

- 存档不动；模组生物的种类写全名。卸掉模组以后读旧档，模组生物被丢掉并写警告，别的不受影响。起名那一组加的字段可以没有，旧存档能读；旧程序读新存档时这个字段被忽略（`save.rs` 的 `MobData` 没有 `deny_unknown_fields`）。
- 回退：整个变更是 main 上的一个合并提交，回退它即可。
