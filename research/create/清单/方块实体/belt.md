# create:belt

- 方块：create:belt
- 渲染器：`com.simibubi.create.content.kinetics.belt.BeltRenderer`（源码 `com/simibubi/create/content/kinetics/belt/BeltRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\belt.json`：78 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 216 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/belt/diagonal_end` | 6 | 是 | 是 |
| `create:block/belt/diagonal_start` | 6 | 是 | 是 |
| `create:block/belt/end` | 6 | 是 | 是 |
| `create:block/belt/end_bottom` | 6 | 是 | 是 |
| `create:block/belt/middle` | 12 | 是 | 是 |
| `create:block/belt/middle_bottom` | 12 | 是 | 是 |
| `create:block/belt/start` | 48 | 是 | 是 |
| `create:block/belt/start_bottom` | 48 | 是 | 是 |
| `create:block/belt_pulley@east` | 48 |  |  |
| `create:block/belt_pulley@north` | 6 |  |  |
| `create:block/belt_pulley@south` | 6 |  |  |
| `create:block/belt_pulley@up` | 6 |  |  |
| `create:block/belt_pulley@west` | 6 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(BeltBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer, int light,
		int overlay) {

		if (!VisualizationManager.supportsVisualization(be.getLevel())) {

			BlockState blockState = be.getBlockState();
			if (!AllBlocks.BELT.has(blockState))
				return;

			BeltSlope beltSlope = blockState.getValue(BeltBlock.SLOPE);
			BeltPart part = blockState.getValue(BeltBlock.PART);
			Direction facing = blockState.getValue(BeltBlock.HORIZONTAL_FACING);
			AxisDirection axisDirection = facing.getAxisDirection();

			boolean downward = beltSlope == BeltSlope.DOWNWARD;
			boolean upward = beltSlope == BeltSlope.UPWARD;
			boolean diagonal = downward || upward;
			boolean start = part == BeltPart.START;
			boolean end = part == BeltPart.END;
			boolean sideways = beltSlope == BeltSlope.SIDEWAYS;
			boolean alongX = facing.getAxis() == Direction.Axis.X;

			PoseStack localTransforms = new PoseStack();
			var msr = TransformStack.of(localTransforms);
			VertexConsumer vb = buffer.getBuffer(RenderType.solid());
			float renderTick = AnimationTickHolder.getRenderTime(be.getLevel());

			msr.center()
					.rotateYDegrees(AngleHelper.horizontalAngle(facing) + (upward ? 180 : 0) + (sideways ? 270 : 0))
					.rotateZDegrees(sideways ? 90 : 0)
					.rotateXDegrees(!diagonal && beltSlope != BeltSlope.HORIZONTAL ? 90 : 0)
					.uncenter();

			if (downward || beltSlope == BeltSlope.VERTICAL && axisDirection == AxisDirection.POSITIVE) {
				boolean b = start;
				start = end;
				end = b;
			}

			DyeColor color = be.color.orElse(null);

			for (boolean bottom : Iterate.trueAndFalse) {

				PartialModel beltPartial = getBeltPartial(diagonal, start, end, bottom);

				SuperByteBuffer beltBuffer = CachedBuffers.partial(beltPartial, blockState)
					.light(light);

				SpriteShiftEntry spriteShift = getSpriteShiftEntry(color, diagonal, bottom);

				// UV shift
				float speed = be.getSpeed();
				if (speed != 0 || be.color.isPresent()) {
					float time = renderTick * axisDirection.getStep();
					if (diagonal && (downward ^ alongX) || !sideways && !diagonal && alongX
						|| sideways && axisDirection == AxisDirection.NEGATIVE)
						speed = -speed;

					float scrollMult = diagonal ? 3f / 8f : 0.5f;

					float spriteSize = spriteShift.getTarget()
						.getV1()
						- spriteShift.getTarget()
							.getV0();

					double scroll = speed * time / (31.5 * 16) + (bottom ? 0.5 : 0.0);
					scroll = scroll - Math.floor(scroll);
					scroll = scroll * spriteSize * scrollMult;

					beltBuffer.shiftUVScrolling(spriteShift, (float) scroll);
				}

				beltBuffer
					.transform(localTransforms)
					.renderInto(ms, vb);

				// Diagonal belt do not have a separate bottom model
				if (diagonal)
					break;
			}

			if (be.hasPulley()) {
				Direction dir = sideways ? Direction.UP
					: blockState.getValue(BeltBlock.HORIZONTAL_FACING)
						.getClockWise();

				Supplier<PoseStack> matrixStackSupplier = () -> {
					PoseStack stack = new PoseStack();
					var stacker = TransformStack.of(stack);
					stacker.center();
					if (dir.getAxis() == Direction.Axis.X) stacker.rotateYDegrees(90);
					if (dir.getAxis() == Direction.Axis.Y) stacker.rotateXDegrees(90);
					stacker.rotateXDegrees(90);
					stacker.uncenter();
					return stack;
				};

				SuperByteBuffer superBuffer = CachedBuffers.partialDirectional(AllPartialModels.BELT_PULLEY,
					blockState, dir, matrixStackSupplier);
				KineticBlockEntityRenderer.standardKineticRotationTransform(superBuffer, be, light)
					.renderInto(ms, vb);
			}
		}

		renderItems(be, partialTicks, ms, buffer, light, overlay);
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
