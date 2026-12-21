# create:valve_handle

- 方块：create:copper_valve_handle, create:white_valve_handle, create:orange_valve_handle, create:magenta_valve_handle, create:light_blue_valve_handle, create:yellow_valve_handle, create:lime_valve_handle, create:pink_valve_handle, create:gray_valve_handle, create:light_gray_valve_handle, create:cyan_valve_handle, create:purple_valve_handle, create:blue_valve_handle, create:brown_valve_handle, create:green_valve_handle, create:red_valve_handle, create:black_valve_handle
- 渲染器：`com.simibubi.create.content.kinetics.crank.HandCrankRenderer`（源码 `com/simibubi/create/content/kinetics/crank/HandCrankRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\valve_handle.json`：1224 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 1224 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:black_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:black_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:black_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:black_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:black_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:black_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:black_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:blue_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:blue_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:brown_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:brown_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:copper_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:copper_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:cyan_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:cyan_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:gray_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:gray_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:green_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:green_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:light_blue_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:light_gray_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:lime_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:lime_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:magenta_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:magenta_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:orange_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:orange_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:pink_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:pink_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:purple_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:purple_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:red_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:red_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:white_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:white_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=down,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=down,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=east,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=east,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=north,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=north,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=south,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=south,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=up,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=up,waterlogged=true]` | 6 |  |  |
| `create:yellow_valve_handle[facing=west,waterlogged=false]` | 6 |  |  |
| `create:yellow_valve_handle[facing=west,waterlogged=true]` | 6 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(HandCrankBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		if (be.shouldRenderShaft())
			super.renderSafe(be, partialTicks, ms, buffer, light, overlay);

		if (VisualizationManager.supportsVisualization(be.getLevel()))
			return;

		Direction facing = be.getBlockState()
			.getValue(FACING);
		kineticRotationTransform(be.getRenderedHandle(), be, facing.getAxis(), AngleHelper.rad(be.getIndependentAngle(partialTicks)), light)
			.renderInto(ms, buffer.getBuffer(RenderType.solid()));
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
