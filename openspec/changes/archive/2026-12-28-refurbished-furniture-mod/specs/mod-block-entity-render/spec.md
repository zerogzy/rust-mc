## ADDED Requirements

### Requirement: 按路径取的贴图和单独的模型

模组 SHALL 能登记世界里用的贴图和不属于哪个方块、物品的模型（照 `ModelEvent.RegisterStandalone`），在方块实体渲染器里画单个的四边形和这些模型。四边形 SHALL 能自己定颜色、不透明度、光照和进不进半透明那一遍。

#### Scenario: 浴缸里的水

- **WHEN** 模组给有水的浴缸画一个带贴图的半透明四边形
- **THEN** 水面在浴缸里，隔着它看得到缸底
