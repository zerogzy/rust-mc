# create:packager

- 方块：create:packager
- 渲染器：`com.simibubi.create.content.logistics.packager.PackagerRenderer`（源码 `com/simibubi/create/content/logistics/packager/PackagerRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\packager.json`：24 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 48 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/packager/hatch_closed` | 24 |  |  |
| `create:block/packager/tray` | 24 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(PackagerBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		super.renderSafe(be, partialTicks, ms, buffer, light, overlay);

		ItemStack renderedBox = be.getRenderedBox();
		float trayOffset = be.getTrayOffset(partialTicks);
		BlockState blockState = be.getBlockState();
		Direction facing = blockState.getValue(PackagerBlock.FACING)
			.getOpposite();
		
		if (!VisualizationManager.supportsVisualization(be.getLevel())) {
			var hatchModel = getHatchModel(be);

			SuperByteBuffer sbb = CachedBuffers.partial(hatchModel, blockState);
			sbb.translate(Vec3.atLowerCornerOf(facing.getNormal())
					.scale(.49999f))
				.rotateYCenteredDegrees(AngleHelper.horizontalAngle(facing))
				.rotateXCenteredDegrees(AngleHelper.verticalAngle(facing))
				.light(light)
				.renderInto(ms, buffer.getBuffer(RenderType.solid()));

			sbb = CachedBuffers.partial(getTrayModel(blockState), blockState);
			sbb.translate(Vec3.atLowerCornerOf(facing.getNormal())
					.scale(trayOffset))
				.rotateYCenteredDegrees(facing.toYRot())
				.light(light)
				.renderInto(ms, buffer.getBuffer(RenderType.cutoutMipped()));
		}

		if (!renderedBox.isEmpty()) {
			ms.pushPose();
			var msr = TransformStack.of(ms);
			msr.translate(Vec3.atLowerCornerOf(facing.getNormal())
					.scale(trayOffset))
				.translate(.5f, .5f, .5f)
				.rotateYDegrees(facing.toYRot())
				.translate(0, 2 / 16f, 0)
				.scale(1.49f, 1.49f, 1.49f);
			Minecraft.getInstance()
				.getItemRenderer()
				.renderStatic(null, renderedBox, ItemDisplayContext.FIXED, false, ms, buffer, be.getLevel(), light,
					overlay, 0);
			ms.popPose();
		}
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
