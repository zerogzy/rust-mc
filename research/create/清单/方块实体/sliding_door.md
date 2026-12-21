# create:sliding_door

- 方块：create:andesite_door, create:brass_door, create:copper_door, create:train_door, create:framed_glass_door
- 渲染器：`com.simibubi.create.content.decoration.slidingDoor.SlidingDoorRenderer`（源码 `com/simibubi/create/content/decoration/slidingDoor/SlidingDoorRenderer.java`）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\sliding_door.json`：45 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 10 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/andesite_door/fold_left` | 2 | 是 |  |
| `create:block/copper_door/fold_right` | 2 | 是 |  |
| `create:brass_door[facing=north,half=lower,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |
| `create:brass_door[facing=north,half=upper,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |
| `create:framed_glass_door[facing=north,half=lower,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |
| `create:framed_glass_door[facing=north,half=upper,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |
| `create:train_door[facing=north,half=lower,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |
| `create:train_door[facing=north,half=upper,hinge=left,open=false,powered=false,visible=false]` | 1 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(SlidingDoorBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		BlockState blockState = be.getBlockState();
		if (!be.shouldRenderSpecial(blockState))
			return;

		Direction facing = blockState.getValue(DoorBlock.FACING);
		Direction movementDirection = facing.getClockWise();

		if (blockState.getValue(DoorBlock.HINGE) == DoorHingeSide.LEFT)
			movementDirection = movementDirection.getOpposite();

		float value = be.animation.getValue(partialTicks);
		float value2 = Mth.clamp(value * 10, 0, 1);

		VertexConsumer vb = buffer.getBuffer(RenderType.cutoutMipped());
		Vec3 offset = Vec3.atLowerCornerOf(movementDirection.getNormal())
			.scale(value * value * 13 / 16f)
			.add(Vec3.atLowerCornerOf(facing.getNormal())
				.scale(value2 * 1 / 32f));

		if (((SlidingDoorBlock) blockState.getBlock()).isFoldingDoor()) {
			Couple<PartialModel> partials =
				AllPartialModels.FOLDING_DOORS.get(BuiltInRegistries.BLOCK.getKey(blockState.getBlock()));

			boolean flip = blockState.getValue(DoorBlock.HINGE) == DoorHingeSide.RIGHT;
			for (boolean left : Iterate.trueAndFalse) {
				SuperByteBuffer partial = CachedBuffers.partial(partials.get(left ^ flip), blockState);
				float f = flip ? -1 : 1;

				partial.translate(0, -1 / 512f, 0)
					.translate(Vec3.atLowerCornerOf(facing.getNormal())
						.scale(value2 * 1 / 32f));
				partial.rotateCentered(
					Mth.DEG_TO_RAD * AngleHelper.horizontalAngle(facing.getClockWise()), Direction.UP);

				if (flip)
					partial.translate(0, 0, 1);
				partial.rotateYDegrees(91 * f * value * value);

				if (!left)
					partial.translate(0, 0, f / 2f)
						.rotateYDegrees(-181 * f * value * value);

				if (flip)
					partial.translate(0, 0, -1 / 2f);

				partial.light(light)
					.renderInto(ms, vb);
			}

			return;
		}

		for (DoubleBlockHalf half : DoubleBlockHalf.values()) {
			CachedBuffers.block(blockState.setValue(DoorBlock.OPEN, false)
				.setValue(DoorBlock.HALF, half))
				.translate(0, half == DoubleBlockHalf.UPPER ? 1 - 1 / 512f : 0, 0)
				.translate(offset)
				.light(light)
				.renderInto(ms, vb);
		}

	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
