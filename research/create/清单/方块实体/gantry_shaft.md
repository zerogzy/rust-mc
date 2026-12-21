# create:gantry_shaft

- 方块：create:gantry_shaft
- 渲染器：`com.simibubi.create.content.kinetics.base.KineticBlockEntityRenderer`（源码 `com/simibubi/create/content/kinetics/base/KineticBlockEntityRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\gantry_shaft.json`：60 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 60 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:gantry_shaft[facing=down,part=single,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=east,part=single,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=north,part=end,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=north,part=middle,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=north,part=single,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=north,part=single,powered=true]` | 6 |  |  |
| `create:gantry_shaft[facing=north,part=start,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=south,part=single,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=up,part=single,powered=false]` | 6 |  |  |
| `create:gantry_shaft[facing=west,part=single,powered=false]` | 6 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(T be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
							  int light, int overlay) {
		if (VisualizationManager.supportsVisualization(be.getLevel())) return;

		BlockState state = getRenderedBlockState(be);
		RenderType type = getRenderType(be, state);
		renderRotatingBuffer(be, getRotatedModel(be, state), ms, buffer.getBuffer(type), light);
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
