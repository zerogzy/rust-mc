# create:mechanical_arm

- 方块：create:mechanical_arm
- 渲染器：`com.simibubi.create.content.kinetics.mechanicalArm.ArmRenderer`（源码 `com/simibubi/create/content/kinetics/mechanicalArm/ArmRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\mechanical_arm.json`：12 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 84 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/mechanical_arm/base` | 12 |  |  |
| `create:block/mechanical_arm/claw_base` | 12 |  |  |
| `create:block/mechanical_arm/cog` | 12 |  |  |
| `create:block/mechanical_arm/lower_body` | 12 |  |  |
| `create:block/mechanical_arm/upper_body` | 12 |  |  |
| `create:block/mechanical_arm/upper_claw_grip` | 24 | 是 |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(ArmBlockEntity be, float pt, PoseStack ms, MultiBufferSource buffer, int light,
		int overlay) {
		super.renderSafe(be, pt, ms, buffer, light, overlay);

		ItemStack item = be.heldItem;
		boolean hasItem = !item.isEmpty();
		boolean usingFlywheel = VisualizationManager.supportsVisualization(be.getLevel());

		if (usingFlywheel && !hasItem)
			return;

		ItemRenderer itemRenderer = Minecraft.getInstance()
			.getItemRenderer();

		BakedModel bakedModel = itemRenderer.getModel(item, be.getLevel(), null, 0);
		boolean isBlockItem = hasItem && (item.getItem() instanceof BlockItem) && bakedModel.isGui3d();

		VertexConsumer builder = buffer.getBuffer(be.goggles ? RenderType.cutout() : RenderType.solid());
		BlockState blockState = be.getBlockState();

		PoseStack msLocal = new PoseStack();
		var msr = TransformStack.of(msLocal);

		float baseAngle;
		float lowerArmAngle;
		float upperArmAngle;
		float headAngle;
		int color;
		boolean inverted = blockState.getValue(ArmBlock.CEILING);

		boolean rave = be.phase == Phase.DANCING && be.getSpeed() != 0;
		if (rave) {
			float renderTick = AnimationTickHolder.getRenderTime(be.getLevel()) + (be.hashCode() % 64);
			baseAngle = (renderTick * 10) % 360;
			lowerArmAngle = Mth.lerp((Mth.sin(renderTick / 4) + 1) / 2, -45, 15);
			upperArmAngle = Mth.lerp((Mth.sin(renderTick / 8) + 1) / 4, -45, 95);
			headAngle = -lowerArmAngle;
			color = Color.rainbowColor(AnimationTickHolder.getTicks() * 100)
				.getRGB();
		} else {
			baseAngle = be.baseAngle.getValue(pt);
			lowerArmAngle = be.lowerArmAngle.getValue(pt) - 135;
			upperArmAngle = be.upperArmAngle.getValue(pt) - 90;
			headAngle = be.headAngle.getValue(pt);
			color = 0xFFFFFF;
		}

		msr.center();

		if (inverted)
			msr.rotateXDegrees(180);

		if (usingFlywheel)
			doItemTransforms(msr, baseAngle, lowerArmAngle, upperArmAngle, headAngle);
		else
			renderArm(builder, ms, msLocal, msr, blockState, color, baseAngle, lowerArmAngle, upperArmAngle, headAngle,
				be.goggles, inverted && be.goggles, hasItem, isBlockItem, light);

		if (hasItem) {
			ms.pushPose();
			float itemScale = isBlockItem ? .5f : .625f;
			msr.rotateXDegrees(90);
			msLocal.translate(0, isBlockItem ? -9 / 16f : -10 / 16f, 0);
			msLocal.scale(itemScale, itemScale, itemScale);

			ms.last()
				.pose()
				.mul(msLocal.last()
					.pose());

			itemRenderer.render(item, ItemDisplayContext.FIXED, false, ms, buffer, light, overlay, bakedModel);
			ms.popPose();
		}

	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
