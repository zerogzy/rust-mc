# create:weighted_ejector

- 方块：create:weighted_ejector
- 渲染器：`com.simibubi.create.content.logistics.depot.EjectorRenderer`（源码 `com/simibubi/create/content/logistics/depot/EjectorRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\weighted_ejector.json`：48 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 96 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/weighted_ejector/top` | 48 |  |  |
| `create:shaft[axis=x,waterlogged=false]` | 24 |  |  |
| `create:shaft[axis=z,waterlogged=false]` | 24 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(EjectorBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		super.renderSafe(be, partialTicks, ms, buffer, light, overlay);

		float lidProgress = be.getLidProgress(partialTicks);
		float angle = lidProgress * 70;

		if (!VisualizationManager.supportsVisualization(be.getLevel())) {
			SuperByteBuffer model = CachedBuffers.partial(AllPartialModels.EJECTOR_TOP, be.getBlockState());
			applyLidAngle(be, angle, model);
			model.light(light)
					.renderInto(ms, buffer.getBuffer(RenderType.solid()));
		}

		var msr = TransformStack.of(ms);

		float maxTime =
				(float) (be.earlyTarget != null ? be.earlyTargetTime : be.launcher.getTotalFlyingTicks());
		for (IntAttached<ItemStack> intAttached : be.launchedItems) {
			float time = intAttached.getFirst() + partialTicks;
			if (time > maxTime)
				continue;

			ms.pushPose();
			Vec3 launchedItemLocation = be.getLaunchedItemLocation(time);
			msr.translate(launchedItemLocation.subtract(Vec3.atLowerCornerOf(be.getBlockPos())));
			Vec3 itemRotOffset = VecHelper.voxelSpace(0, 2, -1);
			msr.translate(itemRotOffset);

			if (PackageItem.isPackage(intAttached.getValue())) {
				ms.translate(0, 4 / 16f, 0);
				ms.scale(1.5f, 1.5f, 1.5f);
				msr.rotateYDegrees(time * 20);
			} else {
				ms.scale(.5f, .5f, .5f);
				msr.rotateYDegrees(AngleHelper.horizontalAngle(be.getFacing()));
				msr.rotateXDegrees(time * 40);
			}
			msr.translateBack(itemRotOffset);
			Minecraft.getInstance()
				.getItemRenderer()
				.renderStatic(intAttached.getValue(), ItemDisplayContext.FIXED, light, overlay, ms, buffer, be.getLevel(), 0);
			ms.popPose();
		}

		DepotBehaviour behaviour = be.getBehaviour(DepotBehaviour.TYPE);
		if (behaviour == null || behaviour.isEmpty())
			return;

		ms.pushPose();
		applyLidAngle(be, angle, msr);
		msr.center()
			.rotateYDegrees(-180 - AngleHelper.horizontalAngle(be.getBlockState()
				.getValue(EjectorBlock.HORIZONTAL_FACING)))
			.uncenter();
		DepotRenderer.renderItemsOf(be, partialTicks, ms, buffer, light, overlay, behaviour);
		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
