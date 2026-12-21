# create:cuckoo_clock

- 方块：create:cuckoo_clock, create:mysterious_cuckoo_clock
- 渲染器：`com.simibubi.create.content.kinetics.clock.CuckooClockRenderer`（源码 `com/simibubi/create/content/kinetics/clock/CuckooClockRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\cuckoo_clock.json`：48 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 240 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/cuckoo_clock/hour_hand` | 240 | 是 | 是 |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(CuckooClockBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		super.renderSafe(be, partialTicks, ms, buffer, light, overlay);
		if (!(be instanceof CuckooClockBlockEntity))
			return;

		BlockState blockState = be.getBlockState();
		Direction direction = blockState.getValue(CuckooClockBlock.HORIZONTAL_FACING);

		VertexConsumer vb = buffer.getBuffer(RenderType.solid());

		// Render Hands
		SuperByteBuffer hourHand = CachedBuffers.partial(AllPartialModels.CUCKOO_HOUR_HAND, blockState);
		SuperByteBuffer minuteHand = CachedBuffers.partial(AllPartialModels.CUCKOO_MINUTE_HAND, blockState);
		float hourAngle = be.hourHand.getValue(partialTicks);
		float minuteAngle = be.minuteHand.getValue(partialTicks);
		rotateHand(hourHand, hourAngle, direction).light(light)
				.renderInto(ms, vb);
		rotateHand(minuteHand, minuteAngle, direction).light(light)
				.renderInto(ms, vb);

		// Doors
		SuperByteBuffer leftDoor = CachedBuffers.partial(AllPartialModels.CUCKOO_LEFT_DOOR, blockState);
		SuperByteBuffer rightDoor = CachedBuffers.partial(AllPartialModels.CUCKOO_RIGHT_DOOR, blockState);
		float angle = 0;
		float offset = 0;

		if (be.animationType != null) {
			float value = be.animationProgress.getValue(partialTicks);
			int step = be.animationType == Animation.SURPRISE ? 3 : 15;
			for (int phase = 30; phase <= 60; phase += step) {
				float local = value - phase;
				if (local < -step / 3)
					continue;
				else if (local < 0)
					angle = Mth.lerp(((value - (phase - 5)) / 5), 0, 135);
				else if (local < step / 3)
					angle = 135;
				else if (local < 2 * step / 3)
					angle = Mth.lerp(((value - (phase + 5)) / 5), 135, 0);

			}
		}

		rotateDoor(leftDoor, angle, true, direction).light(light)
			.renderInto(ms, vb);
		rotateDoor(rightDoor, angle, false, direction).light(light)
			.renderInto(ms, vb);

		// Figure
		if (be.animationType != Animation.NONE) {
			offset = -(angle / 135) * 1 / 2f + 10 / 16f;
			PartialModel partialModel = (be.animationType == Animation.PIG ? AllPartialModels.CUCKOO_PIG : AllPartialModels.CUCKOO_CREEPER);
			SuperByteBuffer figure =
					CachedBuffers.partial(partialModel, blockState);
			figure.rotateCentered(AngleHelper.rad(AngleHelper.horizontalAngle(direction.getCounterClockWise())), Direction.UP);
			figure.translate(offset, 0, 0);
			figure.light(light)
					.renderInto(ms, vb);
		}

	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
