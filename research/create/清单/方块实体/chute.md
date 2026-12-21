# create:chute

- 方块：create:chute
- 渲染器：`com.simibubi.create.content.logistics.chute.ChuteRenderer`（源码 `com/simibubi/create/content/logistics/chute/ChuteRenderer.java`）
- 状态：**要数据才画**

## 标准答案
- `参考数据\ber\chute.json`：9 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 0 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- `参考数据\scenario\chute_item.json`：真实运转逐刻录制

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
（默认数据下没画零件）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(ChuteBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer, int light,
		int overlay) {
		if (be.item.isEmpty())
			return;
		BlockState blockState = be.getBlockState();
		if (blockState.getValue(ChuteBlock.FACING) != Direction.DOWN)
			return;
		if (blockState.getValue(ChuteBlock.SHAPE) != Shape.WINDOW
			&& (be.bottomPullDistance == 0 || be.itemPosition.getValue(partialTicks) > .5f))
			return;

		renderItem(be, partialTicks, ms, buffer, light, overlay);
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
