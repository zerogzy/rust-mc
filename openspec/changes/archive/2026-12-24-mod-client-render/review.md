# 审查记录

## 7.1 场景对照表

两份规格一共 47 个场景（`client-render-extensions` 21 个、`carryon` 26 个）。测试文件简写：

- A = `crates/client/src/scenario_client_render_extensions.rs`
- B = `crates/modapi/tests/scenario_client_render_extensions.rs`
- C = `mods/carryon/tests/scenario_carryon.rs`
- D = `crates/client/src/scenario_carryon.rs`
- E = `crates/modlist/tests/scenario_mod_loading.rs`

### client-render-extensions

| 需求 | 场景 | 测试 |
|---|---|---|
| 画手之前的事件 | 先主手后副手 | A `hand_event_main_then_off` |
| | 不取消时和原来一样 | A `hand_event_noop_same_as_before` |
| | 取消以后不画手 | A `hand_event_cancel_hides_arm` |
| | 取消以后自己画的留着 | A `hand_event_cancel_keeps_own_drawing` |
| | 第三人称不触发 | A `hand_event_not_in_third_person` |
| | 旁观模式不触发 | A `hand_event_not_in_spectator` |
| 世界画图接口 | 画一个方块 | A `world_graphics_block` |
| | 画物品模型 | A `world_graphics_item` |
| | 层里画的不带手的标记 | A `world_graphics_layer_not_hand` |
| | 画实体 | A `world_graphics_entity` |
| 玩家模型的层 | 第三人称调用一次 | A `layer_called_once_third_person` |
| | 层的先后 | B `layer_order` |
| | 第一人称不调用 | A `layer_not_called_first_person` |
| | 旁观模式不调用 | A `layer_not_called_spectator` |
| | 层的 id 重复 | B `layer_duplicate_id` |
| 玩家模型姿势的后处理 | 改右臂 | A `setup_anim_sets_right_arm` |
| | 处理器的先后 | A `setup_anim_in_order` |
| | 没有处理器时不变 | A `setup_anim_none_unchanged` |
| | 画出来的手臂跟着改 | A `setup_anim_drawn_arm_follows` |
| 渲染时能读的玩家状态 | 潜行 | A `render_state_crouching` |
| | 读到数据附件 | A `render_state_reads_attachment` |

### carryon

| 需求 | 场景 | 测试 |
|---|---|---|
| Carry On 在模组列表里 | 列表里有 Carry On | E `list_has_carryon` |
| | 不放 jar 也能启动 | D `starts_without_carryon_jar` |
| Carry On 的按键 | 出现在按键设置里 | D `carry_key_in_keybinds_page` |
| 搬起的条件看按键 | 默认设置下潜行右键搬起 | D `default_sneak_click_lifts` |
| | 不按键搬不起来 | D `no_key_click_does_not_lift` |
| | 改绑以后只潜行搬不起来 | D `rebound_sneak_only_does_not_lift` |
| | 改绑以后按新键搬起 | D `rebound_new_key_lifts` |
| | 解绑以后看潜行 | D `unbound_sneak_click_lifts` |
| 不装时搬不起来 | 不装时右键照常 | D `without_carryon_sneak_click_does_not_lift` |
| | 已经搬着的还能放下 | D `without_carryon_carried_chest_can_be_placed` |
| 第一人称的画法 | 搬着熔炉 | C `first_person_furnace` |
| | 搬着箱子 | C `first_person_chest` |
| | 两只手各画一遍 | C `first_person_both_hands` |
| | 搬着动物 | C `first_person_beast` |
| | 没搬东西 | C `first_person_nothing` |
| 第三人称的层 | 站着搬熔炉 | C `layer_standing_furnace` |
| | 潜行搬熔炉 | C `layer_crouching_furnace` |
| | 游泳姿势搬熔炉 | C `layer_swimming_furnace` |
| | 站着搬箱子 | C `layer_standing_chest` |
| | 搬着动物 | C `layer_beast` |
| | 没搬东西 | C `layer_nothing` |
| 手臂姿势 | 站着搬熔炉 | C `arms_standing_furnace` |
| | 潜行搬熔炉 | C `arms_crouching_furnace` |
| | 搬着羊 | C `arms_sheep` |
| | 游泳姿势不改 | C `arms_swimming_unchanged` |
| | 没搬东西不改 | C `arms_nothing_unchanged` |

## 1.3 规格和 jar 字节码的核对

用 JDK 17 `javap -c -p -constants` 读 `carryon-neoforge-26.3-2.12.4.jar`（379,779 字节，sha1 `c30988f6…7165`），反汇编结果只放在会话临时目录。读了这些类：`events.ClientEvents`、`client.render.CarriedObjectRender`、`client.render.CarryRenderHelper`、`client.render.CarryingItemRenderLayer`、`client.render.ICarryOnRenderState`、`mixin.HumanoidModelMixin`、`mixin.EntityRendererMixin`、`mixin.AvatarRendererMixin`、`mixin.PlayerRenderStateMixin`、`client.keybinds.CarryOnKeybinds`、`CarryOnCommonClient`、`events.ModClientEvents`、`utils.SizeHelper`。

逐条核对：

- 「第一人称的画法」：`setupBlockTransformations(first=true)` 是 `scale(2.5)`、`translate(0, -0.5, -1.0)`，然后 `facePlayer(false) != isChest` 时 `YP 180`、`XN 8`（= 绕 X 转 -8°），否则 `XP 8`。对上。`renderHand` 两只手都调 `draw`，`draw` 返回"搬着东西"且 `getPerspective() == 0` 时取消。对上。画的是 `getRenderItemStack`（方块 `asItem` 的物品，显示场合 `NONE`）。对上。
- 「第三人称的层」：`applyBlockTransformations` 是 `ZN 180`（矩阵和绕 Z 转 180° 相同）、`applyGeneralTransformations`（`scale 0.6`、`translate(0,0,-1.35)`、`doSneakCheck` 时 `translate(0,-0.4,0)`、姿势是 `SWIMMING` 或 `FALL_FLYING` 时 `translate(0,0,2.5)` 加 `XP 90`、`translate(0,-0.5,0.65)`）、箱子类 `YP 180`、`translate(0, -(getRenderHeight - 1)/1.2, 0)`。对上。
  - `doSneakCheck` 是"不在飞 且（`isShiftKeyDown` 或 `isCrouching`）"。规格写的"潜行时"按这个实现。
  - 游泳 / 滑翔看的是玩家实体的 `Pose`（`SWIMMING`、`FALL_FLYING`），不是渲染状态里的 `isVisuallySwimming`。实现时用渲染状态的 `is_visually_swimming || is_fall_flying` 近似，记一笔。
- 「手臂姿势」：`HumanoidModelMixin#onSetupAnimations` 的 `x`、`offset`、`z` 和各臂的符号对上。**对不上的一处**：`offset` 用的是 `ICarryOnRenderState.getRenderWidth`，由 `EntityRendererMixin` 填 `CarryRenderHelper.getRenderWidth`：方块是形状包围盒的宽，动物是 `SizeHelper.getEntityWidth × 0.9`（`rotateEntitiesSideways` 是假时）。规格原来写"形状宽"、羊的 `y_rot` 是 ∓0.1/1.5，按 jar 应该是 (0.9 × 0.9 − 1)/1.5 = ∓0.19/1.5。已改规格（单独提交）。
- 「Carry On 的按键」：`CarryOnKeybinds.registerKeybinds` 名字 `key.carry.desc`、默认键 225、分类 `carryon:key.carry.category`。对上。`checkForKeybinds`：`isUnbound` 时看 `isShiftKeyDown`，否则看 `isDown`。对上。

和老移植 `crates/client/src/carry.rs`（照旧版本写的）不一样的地方，5.5 比截图时用来解释：

- 第一人称搬动物：jar `setupEntityTransformations(first=true)` 是 `YP 180`、`scale 0.8`、`translate(0, -h - 0.2, w × 1.3 + 0.1)`；老移植是 `scale 0.8`、`YP 180`、`translate(0, -h - 0.1, w + 0.1)`。
- 第三人称搬动物：jar 在 `applyGeneralTransformations` 之后 `XP 180`、`translate(0, -3.1, -0.65)`、`scale 1.666`、`scale((10 - min(9.9, h·w)) × 0.08)`、`translate(0, h/2 - h/4 + 1, …)`、潜行再 `-0.4`、游泳滑翔 `XN 180` 加 `translate(0, 0.2h - 2, -0.5)`；老移植的顺序和数值不同。
- 第三人称搬方块：jar 从模型的根矩阵开始（层），老移植从玩家脚底自己算朝向和姿势。

## 4.1 `player_model::build` 和 `pose` 的调用处

在 `crates/client/src` 里搜 `player_model::build`、`player_model::pose`、`use crate::player_model::{…build}` 得到的全部调用处，以及各自传的模组上下文：

| 调用处 | 画什么 | 传的上下文 | 层 | 姿势处理器 |
|---|---|---|---|---|
| `camera.rs` `entity_vertices`，`Body::Bound` 分支 | 真实第一人称的身体（`Show::Body`） | 真的（`layers: false`） | 不调（`Show::Body`，Non-Goals） | 调 |
| `camera.rs` `entity_vertices`，第三人称主调用 | 第三人称的自己（`Show::All`，旁观时 `Show::Head`） | 真的（`layers: show == All`） | 调（旁观不调） | 调 |
| `camera.rs` `own_shadow`，`Body::Bound` 分支 | 真实第一人称时补头的影子（`Show::Head`） | 真的（`layers: false`） | 不调 | 调 |
| `camera.rs` `own_shadow`，`Body::Hands` | 第一人称时身体的影子（`Show::All`） | 真的（`layers: false`） | 不调（影子不画层，保持现状：老写法也不往影子里画搬着的方块） | 调（影子里的手臂和改动前一样跟着搬运变） |
| `gui/preview.rs` 66 行 | 物品栏里的小人 | `ModRender::none()` | 不调 | 不调（没有玩家物品栏的上下文；老写法的 `Player.hold` 这里是预览用的假玩家，本来就没有） |
| `realcam.rs` 334 行 `pose(...).head()` | 真实相机跟头的位置 | `ModRender::none()` | — | 不调。只取头的矩阵，Carry On 只改手臂；模组改头的姿势时真实相机不跟（记 debt） |

`player_model.rs` 内部 `build` 调 `pose` 时把同一份上下文传下去。

核对：

- 层进入时的矩阵：原版 `LivingEntityRenderer.submit` 是（`EntityRenderer` 先平移到实体位置加渲染偏移，`AvatarRenderer.getRenderOffset` 潜行时 -2/16）→ `scale(state.scale)` → `setupRotations`（转身体朝向、死亡侧倒、趴下/滑翔放平）→ `scale(-1,-1,1)` → `AvatarRenderer.scale` 的 0.9375 → `translate(0,-1.501,0)`，然后 `model.setupAnim` 再进各层。`build` 里的 `root` 是 `translate(相对相机的位置) · translate(sink) · turn · scale(-1,-1,1) · scale(0.9375) · translate(0,-1.501,0)`，顺序和数值一致，不用补换算。`LayerCtx.pose` 直接给 `root`。
- 渲染状态：原版 `HumanoidMobRenderer.extractHumanoidRenderState` 是 `isCrouching = entity.isCrouching()`（姿势是 CROUCHING）、`isFallFlying = entity.isFallFlying()`、`isVisuallySwimming = entity.isVisuallySwimming()`（姿势是 SWIMMING，或没在滑翔但姿势是 FALL_FLYING）、`swimAmount = getSwimAmount(pt)`。design.md D6 写的 `is_crouching_pose() && !flying`、`swim_amount > 0 且没滑翔` 和原版不一样，照 D6 的"对不上以原版为准"：`is_crouching` 取 `is_crouching_pose()`，`is_visually_swimming` 取 `is_crawling_pose()`（本项目的 `Pose::Crawling` 就是原版的 SWIMMING；没有单独的 FALL_FLYING 姿势，后一半不存在），`is_fall_flying` 取 `gliding > 0`。Carry On 的 `doSneakCheck` 另有"不在飞"的条件，由模组自己判断（它能读 `LocalPlayer`）。
- 姿势处理器的位置：在 `pose()` 里 setupAnim 那段的末尾（老的 Carry On 手臂分支之后、ParCool 的 post 之前）。ParCool 的 `anim_pre` 取消了整个 setupAnim 时，处理器跟着跳过（Mixin 注入在被取消的方法末尾，不会执行）。拿枪时 `Pose::shoulder` 在 `pose()` 之后改姿势，处理器改的手臂会被枪的姿势盖掉，和老写法一样。
- 层在写死的附加物（翅膀、饰品、WarBorn 护甲、草帽、着火、右手拿的物品）之后调；原版 NeoForge `AddLayers` 加的层排在原版层后面，顺序一致。

## 5.3、5.4 移植时的近似和取舍

- `doSneakCheck` 是"不在飞，且按着潜行键或姿势是潜行"。模组拿不到"按着潜行键"和"在飞"，用渲染状态的 `is_crouching`（姿势是潜行）近似：本项目飞行时不进潜行姿势，按着潜行键站着不动时姿势就是潜行，实际差别只在"按着潜行键但姿势还没切过去"的那一刻。
- 游泳 / 滑翔看的是玩家的 `Pose`（`SWIMMING`、`FALL_FLYING`）；用渲染状态的 `is_visually_swimming || is_fall_flying` 近似。本项目没有单独的 `FALL_FLYING` 姿势。
- 脚本（`CarryOnScript`）和模型替换（`ModelOverrideHandler`）没有移植，按"没有脚本、没有替换"走：画的就是方块默认状态 `asItem` 的物品。记 debt。
- `SizeHelper.getEntityWidth/Height` 有配置覆盖表，没有移植，用实体自己的宽高。记 debt。
- 第一人称搬动物：jar 的 `renderHand` 两只手都调 `draw`，动物一帧画两次，位置一样。照搬（mobs.rs 多占一只动物的名额）。
- 搬着的动物：`WorldGraphics::entity` 收到的是进 `EntityRenderer.submit` 时的变换，客户端在 mobs.rs 里照原版 `LivingEntityRenderer.setupRotations` 再乘身体朝向 `rotY(180 - 身体朝向)`（模组把朝向清零了，就是 `rotY(180)`），和老写法 `carry::beast` 最后乘的 `rotY(180)` 一样。
- 搬起的条件：`interact.rs` 右键里加了"`lv.hooks` 的模组列表里有 `carryon`"（遗留，design.md D7）。为此给 `Hooks` 加了 `has_mod`（照 NeoForge `ModList.isLoaded`，3 行）。现有的 `interact.rs` `carry_on` 测试和 `scenario_mod_events.rs` 两个搬运测试照 tasks.md 开头的说明补上了"模组列表里有 carryon"的前提，断言没改。
- `Player.hold` 只有 `pose()` 里老的手臂分支读，删分支时一起删了；赋值只有 `camera.rs` 一处。

## 5.5 debug 客户端截图对照

debug 客户端带 `--offscreen --preset 上次` 截了 `carry:block`、`carry:block3`、`carry:block5`、`carry:beast`、`carry:beast3`，和 1.4 的对照逐张看：

- `carry:block`（第一人称搬箱子）：箱子在胸前，没有手，和对照一样。现在画的是箱子的物品模型（显示场合 NONE），样子和老写法的方块模型一样。
- `carry:block3`（背后看）：手臂往前端着，箱子被身体挡住，和对照一样。两只手边上的小方块是测试视图在玩家前方 2.5 格生成的草方块掉落物，对照图里也有。中间怀疑过手臂没端起来，临时加打印确认运行时姿势处理器调到了、右臂 `x_rot` 是 -1（打印已删）。
- `carry:block5`（正面看）：箱子在胸前、两手端着；箱子比对照高一点。原因是 26.3 的层从模型根算起（design.md D8 第二条），老写法从脚底按 `translate(0, 1.6, 0.65)` 算。
- `carry:beast`（第一人称搬羊）：没有手，羊在胸前，比对照稍远、稍低：jar 是 `translate(0, -h - 0.2, w × 1.3 + 0.1)`，老写法是 `(0, -h - 0.1, w + 0.1)`（1.3 节已记）。
- `carry:beast3`（背后看搬羊）：和对照一样。

截图时日志里有"carryon 的 neoforge.mods.toml 里没有 [[mods]] 的 modId"：jar 的表头写的是 `[[mods]] #mandatory`，`modjar` 不认表头后的注释，语言文件读不到。顺手修了（`modjar` 单独提交）。

## 7.2 自查（只做一次）

通读 `git diff origin/main...HEAD` 里本变更自己的部分（mod-client-ui 合进来的那部分由它自己查），对照 7.1 的表。

- **场景和测试**：47 个场景都有测试（7.1）。现有的手、玩家模型、搬运、真实第一人称的测试没改断言：`carry_on`、`sneak_lift_chest`、`use_on_not_fired_when_carry_on_lifts` 只补了"模组列表里有 carryon"这个前提；场景测试里 3 个画方块的测试挪进子进程、先装物品模型，断言没动。结论：没问题。
- **锁**：`RenderContent::fire_render_hand`、`fire_layers`、`fire_setup_anim` 都只遍历建好以后只读的 `Vec`，不拿锁；carryon 的处理器也不拿锁、没有 static。结论：不会重入，没问题。
- **每帧分配**：画手、`pose`、`build` 里新加的只有栈上的 `ModRender`、`ClientPlayer`、`HumanoidRenderState`、`HumanoidPose`；没装订阅的模组时 `has_render_hand`、`has_setup_anim`、`has_layers` 直接跳过。搬动物时 `ModWorld::entity` 克隆一次 `Mob`、往 `Verts::beasts` 里 push，`main.rs` 用 `mem::take` 取走，所以只在搬动物的那几帧分配。结论：可以接受，记 debt。
- **调用处漏传上下文**：6 处见 4.1，各自传的上下文和设计一致。`preview.rs`、`realcam.rs` 有意传 `none`（4.1 写了理由）。结论：没问题。
- **删掉 `Player.hold` 后**：在 `crates`、`mods` 里搜 `.hold`、`hold:`，剩下的都是别的字段（声音、配方书、枪械界面）。结论：没问题。
- **不装 carryon 时已经搬着东西的存档**：`CarryData` 照常读写（没改）。`interact.rs` 里放下走在 `has_mod` 判断前面，所以照样能放下（测试 `without_carryon_carried_chest_can_be_placed`）；只是手上什么都不画。结论：不坏档，没问题。
- **Carry On 的变换和字节码**：用 javap 抽查 `CarryRenderHelper.applyEntityTransformations`，-3.1、-0.65、1.666、9.9、10、0.08、0.1、0.7 都和 `apply_entity_transformations` 对得上；`setYRot`、`setYHeadRot`、`setXRot` 清零在 `draw_entity` 里也有。结论：没问题。
- **格式**：`camera.rs` 删掉 `hold` 赋值时把下一句挤到了同一行，`hand.rs` 写成了 `let a =if`。只改空白，不改行为，顺手改了（单独提交）。

## 7.6 端到端（release，`afb9e5a`）

`cargo build --release --workspace`，client.exe 10:28（构建 10:25 开始），拿 `e2e.lock`（截图）后跑，全部带 `--offscreen --preset 上次`。

- 现有的截图自测：`tools\模组接口\窗户截图检查.py`、`appleskin截图检查.py` 都通过，退出码 0，品红色像素 0。
- 1.4 那 5 个测试视图，和 `before2\` 的对照逐张看过：
  - `carry:block`（第一人称搬箱子）：没有手，箱子在胸前，位置大小和对照一样。对照左下角的碎屑是那次运行偶然出现的。
  - `carry:block3`、`carry:beast3`（背后看）：和对照一样，背后看不到搬着的东西，两手往前端着。
  - `carry:block5`（正面看）：箱子在胸前、两手端着；比对照高一点（5.5 已解释：26.3 的层从模型根算起）。
  - `carry:beast`（第一人称搬羊）：没有手，羊在胸前，比对照稍远、稍低（1.3、5.5 已解释：jar 的平移和老写法不同）。
  - 截图里没有品红色，没有用户名之类的个人信息。
- **按键设置页没截成**：`--ui-test in:keys`（进世界后打开）和 `--ui-test keys`（标题菜单上直接打开）都等到 180 秒、90 秒超时，按 PID 结束。现有的截图条件要求"已经进世界，并且到了第 60 刻"：`in:` 页面一打开游戏就暂停，刻数不再走；标题菜单上的页面根本不进世界。所以现有工具截不了菜单页，和本变更无关。要截就得改 `main.rs` 里截图的条件，这是共享文件，又在收尾阶段，不改。"按键设置里有 Carry On 的分类"由场景测试 `carry_key_in_keybinds_page` 覆盖（打开按键页，断言有 Carry On 的分类和按键），记 debt。
