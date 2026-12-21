# create:saw

- 方块：create:mechanical_saw
- 渲染器：`com.simibubi.create.content.kinetics.saw.SawRenderer`（源码 `com/simibubi/create/content/kinetics/saw/SawRenderer.java`）
- Flywheel 视觉：`dev.engine_room.flywheel.lib.visualization.SimpleBlockEntityVisualizer`（只当参考；照渲染器做，结果应该一样）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\saw.json`：144 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 288 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- `参考数据\scenario\saw_table.json`：真实运转逐刻录制

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/mechanical_saw/blade_horizontal_active@east` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_active@north` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_active@south` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_active@west` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_inactive@east` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_inactive@north` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_inactive@south` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_inactive@west` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_reversed@east` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_reversed@north` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_reversed@south` | 8 |  |  |
| `create:block/mechanical_saw/blade_horizontal_reversed@west` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_active@down` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_active@up` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_inactive@down` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_inactive@up` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_reversed@down` | 8 |  |  |
| `create:block/mechanical_saw/blade_vertical_reversed@up` | 8 |  |  |
| `create:block/shaft_half@east` | 24 |  |  |
| `create:block/shaft_half@north` | 24 |  |  |
| `create:block/shaft_half@south` | 24 |  |  |
| `create:block/shaft_half@west` | 24 |  |  |
| `create:shaft[axis=x,waterlogged=false]` | 24 |  |  |
| `create:shaft[axis=z,waterlogged=false]` | 24 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(SawBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer, int light,
		int overlay) {
		renderBlade(be, ms, buffer, light);
		renderItems(be, partialTicks, ms, buffer, light, overlay);
		FilteringRenderer.renderOnBlockEntity(be, partialTicks, ms, buffer, light, overlay);

		if (VisualizationManager.supportsVisualization(be.getLevel()))
			return;

		renderShaft(be, ms, buffer, light, overlay);
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
