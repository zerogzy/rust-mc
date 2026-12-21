# create:toolbox

- 方块：create:white_toolbox, create:orange_toolbox, create:magenta_toolbox, create:light_blue_toolbox, create:yellow_toolbox, create:lime_toolbox, create:pink_toolbox, create:gray_toolbox, create:light_gray_toolbox, create:cyan_toolbox, create:purple_toolbox, create:blue_toolbox, create:brown_toolbox, create:green_toolbox, create:red_toolbox, create:black_toolbox
- 渲染器：`com.simibubi.create.content.equipment.toolbox.ToolboxRenderer`（源码 `com/simibubi/create/content/equipment/toolbox/ToolboxRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\toolbox.json`：128 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 384 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/toolbox/drawer` | 256 |  |  |
| `create:block/toolbox/lid/black` | 8 |  |  |
| `create:block/toolbox/lid/blue` | 8 |  |  |
| `create:block/toolbox/lid/brown` | 8 |  |  |
| `create:block/toolbox/lid/cyan` | 8 |  |  |
| `create:block/toolbox/lid/gray` | 8 |  |  |
| `create:block/toolbox/lid/green` | 8 |  |  |
| `create:block/toolbox/lid/light_blue` | 8 |  |  |
| `create:block/toolbox/lid/light_gray` | 8 |  |  |
| `create:block/toolbox/lid/lime` | 8 |  |  |
| `create:block/toolbox/lid/magenta` | 8 |  |  |
| `create:block/toolbox/lid/orange` | 8 |  |  |
| `create:block/toolbox/lid/pink` | 8 |  |  |
| `create:block/toolbox/lid/purple` | 8 |  |  |
| `create:block/toolbox/lid/red` | 8 |  |  |
| `create:block/toolbox/lid/white` | 8 |  |  |
| `create:block/toolbox/lid/yellow` | 8 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(ToolboxBlockEntity blockEntity, float partialTicks, PoseStack ms,
		MultiBufferSource buffer, int light, int overlay) {

		BlockState blockState = blockEntity.getBlockState();
		Direction facing = blockState.getValue(ToolboxBlock.FACING)
			.getOpposite();
		SuperByteBuffer lid =
			CachedBuffers.partial(AllPartialModels.TOOLBOX_LIDS.get(blockEntity.getColor()), blockState);
		SuperByteBuffer drawer = CachedBuffers.partial(AllPartialModels.TOOLBOX_DRAWER, blockState);

		float lidAngle = blockEntity.lid.getValue(partialTicks);
		float drawerOffset = blockEntity.drawers.getValue(partialTicks);

		VertexConsumer builder = buffer.getBuffer(RenderType.cutoutMipped());
		lid.center()
			.rotateYDegrees(-facing.toYRot())
			.uncenter()
			.translate(0, 6 / 16f, 12 / 16f)
			.rotateXDegrees(135 * lidAngle)
			.translate(0, -6 / 16f, -12 / 16f)
			.light(light)
			.renderInto(ms, builder);

		for (int offset : Iterate.zeroAndOne) {
			drawer.center()
					.rotateYDegrees(-facing.toYRot())
					.uncenter()
					.translate(0, offset * 1 / 8f, -drawerOffset * .175f * (2 - offset))
					.light(light)
					.renderInto(ms, builder);
		}

	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
