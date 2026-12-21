# create:desk_bell

- 方块：create:desk_bell
- 渲染器：`com.simibubi.create.content.redstone.deskBell.DeskBellRenderer`（源码 `com/simibubi/create/content/redstone/deskBell/DeskBellRenderer.java`）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\desk_bell.json`：24 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 24 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- `参考数据\scenario\bell_ring.json`：真实运转逐刻录制

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/desk_bell/bell` | 12 |  |  |
| `create:block/desk_bell/plunger` | 12 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(DeskBellBlockEntity blockEntity, float partialTicks, PoseStack ms,
		MultiBufferSource buffer, int light, int overlay) {
		BlockState blockState = blockEntity.getBlockState();
		float p = blockEntity.animation.getValue(partialTicks);
		if (p < 0.004 && !blockState.getOptionalValue(DeskBellBlock.POWERED)
			.orElse(false))
			return;

		float f = (float) (1 - 4 * Math.pow((Math.max(p - 0.5, 0)) - 0.5, 2));
		float f2 = (float) (Math.pow(p, 1.25f));

		Direction facing = blockState.getValue(DeskBellBlock.FACING);

		CachedBuffers.partial(AllPartialModels.DESK_BELL_PLUNGER, blockState)
			.center()
			.rotateYDegrees(AngleHelper.horizontalAngle(facing))
			.rotateXDegrees(AngleHelper.verticalAngle(facing) + 90)
			.uncenter()
			.translate(0, f * -.75f / 16f, 0)
			.light(light)
			.overlay(overlay)
			.renderInto(ms, buffer.getBuffer(RenderType.solid()));

		CachedBuffers.partial(AllPartialModels.DESK_BELL_BELL, blockState)
			.center()
			.rotateYDegrees(AngleHelper.horizontalAngle(facing))
			.rotateXDegrees(AngleHelper.verticalAngle(facing) + 90)
			.translate(0, -1 / 16, 0)
			.rotateXDegrees(f2 * 8 * Mth.sin(p * Mth.PI * 4 + blockEntity.animationOffset))
			.rotateZDegrees(f2 * 8 * Mth.cos(p * Mth.PI * 4 + blockEntity.animationOffset))
			.translate(0, 1 / 16, 0)
			.scale(0.995f)
			.uncenter()
			.light(light)
			.overlay(overlay)
			.renderInto(ms, buffer.getBuffer(RenderType.solid()));
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
