# create:factory_panel

- 方块：create:factory_gauge
- 渲染器：`com.simibubi.create.content.logistics.factoryBoard.FactoryPanelRenderer`（源码 `com/simibubi/create/content/logistics/factoryBoard/FactoryPanelRenderer.java`）
- 状态：**要数据才画**

## 标准答案
- `参考数据\ber\factory_panel.json`：8 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 0 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- **还没有场景录制**（默认数据下不画，要物品/流体/文字/结构才画）

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
（默认数据下没画零件）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(FactoryPanelBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		super.renderSafe(be, partialTicks, ms, buffer, light, overlay);
		for (FactoryPanelBehaviour behaviour : be.panels.values()) {
			if (!behaviour.isActive())
				continue;
			if (behaviour.getAmount() > 0)
				renderBulb(behaviour, partialTicks, ms, buffer, light, overlay);
			for (FactoryPanelConnection connection : behaviour.targetedBy.values())
				renderPath(behaviour, connection, partialTicks, ms, buffer, light, overlay);
			for (FactoryPanelConnection connection : behaviour.targetedByLinks.values())
				renderPath(behaviour, connection, partialTicks, ms, buffer, light, overlay);
		}
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
