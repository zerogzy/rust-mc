# Design

## Context

动机见 proposal.md。这里只写影响做法的现状。本变更在客户端线第 1 段 `mod-client-ui` 合回 main 之后做，用它做好的东西：`Registrar::ext`、`modapi::client`（`ClientRegistrar`、`KeyMapping`、`LocalPlayer`、`ClientTick`）、`crates/client/src/modkeys.rs`、`modtest::client`。

引擎里已经有一份写死的 Carry On（照旧版本源码移植的）：

- 逻辑：`crates/sim/src/haul.rs`（`Load`、`movable`、`Edits::lift` / `put_down`、`Mobs::lift` / `set_beast` / `heap`）、`crates/client/src/interact.rs` 的 `lift`（约 1989 行）和 `put`（约 2015 行）、`crates/client/src/inventory.rs` 的 `Inventory.carry`、存档 `save.rs` 的 `CarryData`、切快捷栏和丢物品等处写死的拦截。搬起的判断在右键事件 `UseItemOn` 之前（`interact.rs` 约 1431 行）。**这些这次不动。**
- 画法，这次要搬走的：
  - `crates/client/src/carry.rs`（88 行）：`general`、`block_third`、`block_first`、`beast`。
  - `hand.rs` 的 `Hands::build`（141 行起）：开头有一段"搬着东西就不画手，方块用 `live::block_hand` 画在胸前，然后返回"。
  - `camera.rs` 的 `entity_vertices`（1516 行起）：第一人称分支调 `hands.build`；第三人称在 `player_model::build` 之前调 `carry::block_third` 加 `live::block`；1596 行附近调 `carry::beast` 把抱着的动物交给 `mobs.rs`。
  - `player_model.rs` 的 `pose()`（181 行起，337～346 行是 Carry On 的手臂分支，读 `p.hold`）；`camera.rs` 537 行每刻从 `inv.carry` 填 `p.hold`。`realcam.rs` 334 行也调 `pose()`。
  - `player_model::build`（401 行起）：433～477 行依次是写死的附加物（鞘翅、`curio::worn`、`warborn::worn`、草帽、火、手上的物品），没有统一的层。它直接读 `Player`，没有渲染状态这样的中间结构。
- 画东西的手段都是往本帧的 `blockitem::Verts` 里追加 CPU 算好的顶点：方块模型用 `live::block(out, id, seed, m, light, white)`，第一人称用 `live::block_hand(out, id, m, to_world, light)`（顶点带"手"的标记，用手的投影、深度压到最前）；物品模型用 `blockitem::paint_at` 加 `emit_paint`。不用改 `gfx`。
- 现成的测试视图：`--ui-test carry:block`、`carry:beast`，后面加 `3` 是背后看、加 `5` 是正面看（`main.rs` 约 675 行）。

对照的原件：NeoForge 26.3（`reference/NeoForge-26.3/src/client/java/net/neoforged/neoforge/client/event/RenderHandEvent.java`、`EntityRenderersEvent.java`）、原版 26.3（`renderer/entity/layers/RenderLayer.java`、`renderer/entity/player/AvatarRenderer.java`、`renderer/entity/state/HumanoidRenderState.java`、`model/HumanoidModel.java`）、Carry On `carryon-neoforge-26.3-2.12.4.jar`（379,779 字节）。

## Goals / Non-Goals

**Goals:**

- 模组只依赖 `modapi` 就能：在第一人称替换手的画法、给玩家模型加层、改玩家模型的姿势、在世界里画方块、物品和实体。
- Carry On 的画法和按键全部在 `mods/carryon` 里，`crates/client` 里不留它的渲染代码。
- 默认设置下玩家的操作和现在一样；画面以 26.3 的 jar 为准。

**Non-Goals（实施时逐条抄进 `debt.md`）：**

- 把搬运的逻辑（搬起、放下、限制、减速、死亡时放下、存档）迁成模组：冲刺后作为第一个迁移的老模块做，要用的事件和命令由 sim 线的 `mod-interaction-events` 备好。迁完以后删掉 D7 的遗留衔接。
- 实体渲染器、实体模型、方块实体渲染器的注册（`EntityRenderersEvent.RegisterRenderers`、`RegisterLayerDefinitions`）；给别的实体加层。
- `RenderLevelStageEvent` 这类世界渲染各阶段的事件；粒子；物品的自定义渲染（`IClientItemExtensions`）；着色器。
- `RenderHandEvent` 的 `interpolatedPitch`、`swingProgress`、`equipProgress`；`RenderArmEvent`。
- 物品栏里的小人（`gui/preview.rs`）、真实第一人称看到的身体（`realcam` 的 `Body::Bound`）、自己的影子上画模组的层：这三处现在就不画搬着的东西，保持现状。
- 老模块的枪自己画手的时候不触发画手事件（现状是整段跳过 `hands.build`）。
- Carry On 的模型覆盖（`modelOverrides` 默认 3 条）、脚本、客户端配置（固定为默认值：`facePlayer` 假、`rotateEntitiesSideways` 假、`renderArms` 真）。
- 性能验收（`docs/冲刺.md` 临时例外第 3 条）。

## Decisions

### D1 接口放 `modapi::client::render`，注册的内容单独一份

- 新文件 `crates/modapi/src/client/render.rs`，`crates/modapi/src/client.rs` 里只加一行 `pub mod render;`。
- 注册用另一个扩展 trait `RenderRegistrar`（给 `Registrar` 实现），内容存在扩展槽里的 `RenderContent`，不改第 1 段的 `ClientRegistrar` 和 `ClientContent`：

  | 方法 | 照的原件 |
  |---|---|
  | `on_render_hand(f)` | `RenderHandEvent` |
  | `register_player_layer(id, layer)` | `EntityRenderersEvent.AddLayers` 里对玩家渲染器 `addLayer` |
  | `on_humanoid_setup_anim(f)` | Mixin 注入点 `HumanoidModel#setupAnim` 末尾（Carry On 的 `HumanoidModelMixin`） |

- 类型：`RenderHand { hand, pose, partial_tick, stack, light, state }` 加 `cancel()`；`WorldGraphics`（trait）；`LayerCtx { pose, light, state, model }`；`HumanoidPose`（`head`、`body`、`right_arm`、`left_arm`、`right_leg`、`left_leg`，每个是 `PartPose { x, y, z, x_rot, y_rot, z_rot }`，名字照 `ModelPart`）；`HumanoidRenderState { is_crouching, is_fall_flying, is_visually_swimming, swim_amount, player: &dyn LocalPlayer }`；`InteractionHand`；`ItemDisplayContext`（这次只用到 `None`，成员照原版列全）。
- 处理器都是 `Fn + Send + Sync + 'static`，按追加的先后调用（模组按列表顺序初始化）。层的 id 重复用 `Registrar::error` 报。

### D2 画手之前的事件

- 在 `Hands::build` 里触发：算出 `base`（手的相机空间）以后，画主手之前触发一次（主手），画副手那部分之前再触发一次（副手；副手没东西可画时也触发，照 `ItemInHandRenderer.renderHandsWithItems` 对两只手各调一次 `ClientHooks.renderSpecificFirstPersonHand`）。取消了就跳过这只手原来的画法。
- 事件的 `pose` 就是 `Hands::base` 的第一个返回值（视角晃动乘转头滞后），对应原版进 `renderHandsWithItems` 以后、分到每只手之前的 `PoseStack`。
- 触发的条件就是现在调 `hands.build` 的条件（第一人称、不是旁观、没在睡觉、不是老模块的枪在画手）。
- `Hands::build` 开头那段 Carry On 的分支删掉，`carry` 参数去掉。

### D3 世界画图接口

- `WorldGraphics`（trait）三个方法：`block(state, pose, light)`、`item(stack, display, pose, light)`、`entity(mob, pose)`。`pose` 是 `Mat4`，相对相机。
- 客户端的实现放新文件 `crates/client/src/modworld.rs`，包着 `&mut blockitem::Verts` 和一个"这一帧模组要画的动物"的列表，分两种场合：
  - 画手事件里：方块走 `live::block_hand`，物品模型走 `emit_paint` 的第一人称那条路（顶点带"手"的标记，法线转回世界朝向）。
  - 层里：方块走 `live::block`，物品模型走 `paint_at` 加 `emit_paint`。
  - 物品模型以原点为中心（原版物品渲染先平移 -0.5）；显示场合 `None` 是不套任何摆法。
  - `entity`：把（动物的数据，摆放矩阵）记进列表，`mobs.rs` 收集这一帧要画的动物时一起画，就是现在 `carry::beast` 的结果走的那条路。
- 测试用的实现 `modtest::client::RecordedWorld`：按顺序记下每次调用（种类、方块或物品、显示场合、矩阵、光照）。

### D4 玩家模型的层

- 在 `player_model::build` 里，写死的附加物之后调各层。`LayerCtx.pose` 是 `build` 里算好的模型根矩阵（对应原版进 `RenderLayer.submit` 时的 `PoseStack`：已经做过身体朝向、上下翻转和 1.501 的平移）。实施时用原版 `LivingEntityRenderer.submit` 核对这个矩阵的朝向和原点，对不上时在给模组之前补一个换算，让模组照 jar 的数值写就能对上。
- `Show::Head`（旁观）不调（照 `AvatarRenderer.shouldRenderLayers`）；`Show::Body`（真实第一人称的身体）不调（保持现状，见 Non-Goals）。
- `build` 和 `pose` 现在只拿到 `&Player`，没有物品栏，读不到搬着什么。两个函数各加一个参数（模组渲染要的上下文：`RenderContent` 和一个 `&dyn LocalPlayer`），所有调用处都传；没有模组内容时传空，走原来的路径。

### D5 姿势的后处理

- 在 `pose()` 的末尾调各处理器，给 `&mut HumanoidPose` 和 `&HumanoidRenderState`。`Pose` 的 6 个 `PartPose` 字段现在是私有的，和 `HumanoidPose` 之间互转（或者直接让 `HumanoidPose` 借用它们）。
- `pose()` 里 337～346 行 Carry On 的手臂分支删掉。`realcam.rs` 调 `pose()` 的地方照样会走处理器（真实第一人称里手臂的姿势现在就跟着搬运变，保持）。
- `Player.hold` 只有这一处读：删掉分支以后把 `camera.rs` 537 行的赋值和这个字段一起删（先搜一遍确认没有别的读者；`Player.burden` 是逻辑用的，不动）。

### D6 渲染状态

- `HumanoidRenderState` 在画之前从 `Player` 现算：`is_crouching` 取 `p.is_crouching_pose() && !p.flying`（`carry.rs` 现在用的判断），`is_visually_swimming` 取 `p.swim_amount_at(pt) > 0` 且没在滑翔，`is_fall_flying` 取 `p.gliding > 0`，`swim_amount` 取 `p.swim_amount_at(pt)`。实施时用原版 `AvatarRenderer.extractRenderState` 核对这几个标志的算法，对不上的以原版为准。
- `LocalPlayer` 加一个方法 `attachments()`，返回玩家的数据附件（`sim` 的 `Attachments`，`modapi` 已经重新导出），模组用自己的附件键读。

### D7 和老逻辑的衔接（遗留，逻辑迁成模组以后删）

三处都在代码里标明"遗留：Carry On 的逻辑迁成模组以后删"，并记进 `debt.md`：

- `LocalPlayer` 加 `legacy_carry() -> Option<&sim::haul::Load>`：客户端的实现返回 `Inventory.carry`。模组的画法靠它知道搬着什么。逻辑迁完以后改成读模组自己的数据附件（jar 里是 `carryon:carry_on_data`）。
- 搬起的条件：`interact.rs` 里搬起之前的判断，从"玩家在潜行"改成问一个函数：`carryon` 的按键注册了而且绑着键，就看它是不是按着；没绑键，看玩家是不是潜行；模组列表里没有 `carryon`，不能搬。这个函数放 `crates/client/src/modkeys.rs`，按名字 `key.carry.desc` 找按键。引擎按名字找一个模组的按键是反着依赖，只因为逻辑还没迁。
- jar 里按键的状态是客户端每刻发现变化时发包、服务端存进 `keyPressed`；这里单进程，搬起时直接读按键的当前状态，效果一样。

### D8 试点 Carry On 的客户端部分（`mods/carryon`）

- 照 jar 的字节码移植：`events.ClientEvents#renderHand`、`client.render.CarriedObjectRender`（`drawBlock`、`drawEntity`）、`client.render.CarryRenderHelper`（`setupBlockTransformations`、`getRenderItemStack`、`isChest` 等）、`client.render.CarryingItemRenderLayer`、`mixin.HumanoidModelMixin`、`client.keybinds.CarryOnKeybinds`。类的完整路径用 `python -I` 列 jar 目录确认。用 JDK 17 的 `javap -c -p -classpath <jar> <类名>` 读，只读不执行，反汇编结果不进仓库。每个 Rust 文件头写来源。
- 现有的 `carry.rs` 是照旧版本写的，可以对着看，但以 26.3 的 jar 为准。已知不一样的地方：
  - 26.3 画的是方块对应物品的模型（显示场合 `NONE`），老移植画的是方块模型。
  - 26.3 的第三人称是玩家模型上的一个层，变换从模型的根算起；老移植是在画玩家模型之前自己从玩家位置算（`general`）。
  - 26.3 第一人称主手、副手的事件各画一遍，一帧画两次。
- **规格里的数字是照字节码摘出来的。实施时发现规格和 jar 对不上，以 jar 为准：先改规格（单独提交），在 `review.md` 记一笔，再写代码。** 搬动物的变换规格里没写数值，照 `drawEntity` 的字节码移植，并和现有的 `carry::beast` 对照，差别记进 `review.md`。
- 模组结构：`mods/carryon/src/lib.rs`（`MOD`、`init`）、`client.rs`（按键、画手事件、层、姿势）。sim 线以后迁逻辑时加别的文件。资源：`r.resources_from_jar("2.12.4")`，只读语言文件。
- `crates/modlist` 的 `ALL` 末尾加 `&carryon::MOD`。

### D9 测试手段

- 纯逻辑（注册、层的先后、id 重复）：`crates/modapi/tests/scenario_client_render_extensions.rs`。
- 要客户端真实渲染代码的（画手事件的触发和取消、世界画图接口、层的调用、姿势后处理、渲染状态）：`crates/client/src/scenario_client_render_extensions.rs`，直接调 `Hands::build`、`player_model::build`、`pose`，检查生成的 `Verts` 和姿势。这几个函数是纯 CPU 的，不需要窗口和显卡。"和原来逐个一样"的场景：在改动之前先把对照数据存下来（见 tasks 第 1 组），改完以后比。
- Carry On 的画法：`mods/carryon/tests/scenario_carryon.rs`，用 `modtest::client::RecordedWorld`、假的 `LocalPlayer`（能设 `legacy_carry`）和手工造的渲染状态，比矩阵（每个分量差不超过 1e-5）。
- 按键和搬起的条件、不装时搬不起来：`crates/client/src/scenario_carryon.rs`，走 `interact.rs` 的真实右键路径；按键的状态通过句柄直接设。
- 端到端（release 客户端 `--offscreen --preset 上次`）：现成的测试视图 `carry:block`、`carry:block3`、`carry:block5`、`carry:beast`、`carry:beast3`。改动之前先各截一张存到本变更目录外的临时目录当对照；改完再截，自己逐张对着看：方块和动物在胸前、手臂往前端着、第一人称没有手。和对照不一样的地方要能用 D8 列的三条或 `review.md` 里记的 jar 差别解释。再加一张按键设置页的截图（有 Carry On 的分类）。

### D10 和 sim 线同时改的文件

sim 线的 `mod-interaction-events` 同时在做，会动 `crates/client/src/interact.rs`（触发新事件）、`crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modapi/src/client.rs`（客户端到服务端的消息）、`crates/modlist/src/lib.rs`（多半不动）。本变更在 `interact.rs` 里只改搬起条件那一处判断，在 `modapi/src/client.rs` 里只加一行 `pub mod render;` 和 `LocalPlayer` 的两个方法，其余放新文件。谁后合回 main 谁在 merge 时解决冲突，两边的新增都留着。

## Risks / Trade-offs

- [模型根矩阵和原版层的坐标系对不上，照 jar 的数值画出来位置不对] → D4 写了先核对、必要时补换算；端到端的截图和改动前对照。
- [物品模型和方块模型画出来不一样（箱子这类特殊模型）] → 端到端截图里看箱子；物品模型画不对时，先保留画方块模型的做法，把差别记进 `debt.md`，并在收尾说明里写明。
- [`pose()` 和 `build` 加参数牵动多个调用处] → 先搜出全部调用处（含 `realcam.rs`、`gui/preview.rs`、影子），一次改完；"没有处理器时不变"的场景守着。
- [搬起条件改成看按键以后，默认设置下操作变了] → 默认键和潜行键相同；场景"默认设置下潜行右键搬起"守着。用户把潜行键改过的，两个键就不是同一个了，这是 jar 的行为，收尾说明里写明。
- [逻辑没迁，模组只有画法，接口没有被完整的模组验证] → 明说：这次验证的是渲染扩展点和按键；逻辑的迁移留到冲刺后。
- [时间不够] → tasks.md 开头的砍线：只砍"搬动物的画法走接口"这一项时的退路写在那里。

## Migration Plan

- 存档和设置文件不动（按键的绑定走第 1 段的 `mod_keys`）。
- 回退：整个变更是 main 上的一个合并提交，回退它即可，老画法随回退回来。
