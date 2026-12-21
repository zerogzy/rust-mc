# create:simple_kinetic

- 方块：create:shaft, create:cogwheel, create:large_cogwheel
- 渲染器：`com.simibubi.create.content.kinetics.simpleRelays.BracketedKineticBlockEntityRenderer`（源码 `com/simibubi/create/content/kinetics/simpleRelays/BracketedKineticBlockEntityRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\simple_kinetic.json`：108 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 144 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- `参考数据\scenario\mixer_basin.json`：真实运转逐刻录制

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/cogwheel_shaft@east` | 12 |  |  |
| `create:block/cogwheel_shaft@south` | 12 |  |  |
| `create:block/cogwheel_shaft@up` | 12 |  |  |
| `create:block/large_cogwheel_shaftless@east` | 12 |  |  |
| `create:block/large_cogwheel_shaftless@south` | 12 |  |  |
| `create:block/large_cogwheel_shaftless@up` | 12 |  |  |
| `create:cogwheel[axis=x,waterlogged=false]` | 6 |  |  |
| `create:cogwheel[axis=x,waterlogged=true]` | 6 |  |  |
| `create:cogwheel[axis=y,waterlogged=false]` | 6 |  |  |
| `create:cogwheel[axis=y,waterlogged=true]` | 6 |  |  |
| `create:cogwheel[axis=z,waterlogged=false]` | 6 |  |  |
| `create:cogwheel[axis=z,waterlogged=true]` | 6 |  |  |
| `create:shaft[axis=x,waterlogged=false]` | 6 |  |  |
| `create:shaft[axis=x,waterlogged=true]` | 6 |  |  |
| `create:shaft[axis=y,waterlogged=false]` | 6 |  |  |
| `create:shaft[axis=y,waterlogged=true]` | 6 |  |  |
| `create:shaft[axis=z,waterlogged=false]` | 6 |  |  |
| `create:shaft[axis=z,waterlogged=true]` | 6 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(BracketedKineticBlockEntity be, float partialTicks, PoseStack ms,
		MultiBufferSource buffer, int light, int overlay) {

		if (VisualizationManager.supportsVisualization(be.getLevel()))
			return;

		if (!AllBlocks.LARGE_COGWHEEL.has(be.getBlockState())) {
			super.renderSafe(be, partialTicks, ms, buffer, light, overlay);
			return;
		}

		// Large cogs sometimes have to offset their teeth by 11.25 degrees in order to
		// mesh properly

		VertexConsumer vc = buffer.getBuffer(RenderType.solid());
		Axis axis = getRotationAxisOf(be);
		Direction facing = Direction.fromAxisAndDirection(axis, AxisDirection.POSITIVE);
		renderRotatingBuffer(be,
			CachedBuffers.partialFacingVertical(AllPartialModels.SHAFTLESS_LARGE_COGWHEEL, be.getBlockState(), facing),
			ms, vc, light);

		float angle = getAngleForLargeCogShaft(be, axis);
		SuperByteBuffer shaft =
			CachedBuffers.partialFacingVertical(AllPartialModels.COGWHEEL_SHAFT, be.getBlockState(), facing);
		kineticRotationTransform(shaft, be, axis, angle, light);
		shaft.renderInto(ms, vc);

	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
