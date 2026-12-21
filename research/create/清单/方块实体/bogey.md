# create:bogey

- 方块：create:small_bogey, create:large_bogey
- 渲染器：`com.simibubi.create.content.trains.bogey.BogeyBlockEntityRenderer`（源码 `com/simibubi/create/content/trains/bogey/BogeyBlockEntityRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\bogey.json`：8 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 56 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/track/bogey/bogey_drive` | 4 |  |  |
| `create:block/track/bogey/bogey_drive_belt` | 4 | 是 | 是 |
| `create:block/track/bogey/bogey_drive_piston` | 4 |  |  |
| `create:block/track/bogey/bogey_drive_wheel` | 4 |  |  |
| `create:block/track/bogey/bogey_drive_wheel_pin` | 4 |  |  |
| `create:block/track/bogey/bogey_frame` | 4 |  |  |
| `create:block/track/bogey/bogey_wheel` | 8 |  |  |
| `create:shaft[axis=x,waterlogged=false]` | 8 |  |  |
| `create:shaft[axis=z,waterlogged=false]` | 16 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(T be, float partialTicks, PoseStack ms, MultiBufferSource buffer, int light,
		int overlay) {
		BlockState blockState = be.getBlockState();
		if (!(blockState.getBlock() instanceof AbstractBogeyBlock<?> bogey)) {
			return;
		}

		float angle = be.getVirtualAngle(partialTicks);
		ms.pushPose();
		ms.translate(.5f, .5f, .5f);
		if (blockState.getValue(AbstractBogeyBlock.AXIS) == Direction.Axis.X)
			ms.mulPose(Axis.YP.rotationDegrees(90));
		be.getStyle().render(bogey.getSize(), partialTicks, ms, buffer, light, overlay, angle, be.getBogeyData(), false);
		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
