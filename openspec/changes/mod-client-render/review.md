# 审查记录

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
