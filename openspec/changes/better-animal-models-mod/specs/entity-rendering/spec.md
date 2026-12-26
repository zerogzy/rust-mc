## REMOVED Requirements

### Requirement: 没有模组登记时原有生物的画法不变

**Reason**: 牛、猪、羊、鸡、狼、狐狸、猫改走登记的渲染器（引擎登记原版的），内置的模型表里不再有它们，图集也不再是固定的 1024×512。

**Migration**: 换成下面的「模组登记的不影响别的生物」。

## ADDED Requirements

### Requirement: 模组登记的不影响别的生物

没有模组登记模型层和渲染器时，客户端 SHALL 只加载原版的动物和内置的生物。有模组登记时，它没有登记渲染器的生物，模型、皮在图集里的位置和每帧的结果 SHALL 不变。

#### Scenario: 只有原版的动物和内置的生物

- **WHEN** 模组列表只有 `incontrol`，加载生物模型，画牛、鸡、鹿、羊各一帧
- **THEN** 模型和图集与不给模组内容时加载的一样；牛、鸡、鹿各 1 次绘制，羊连羊毛 2 次

#### Scenario: 原有生物一帧的结果

- **WHEN** 模组列表里有登记了层、渲染器和贴图的测试模组；画一帧，世界里只有一头牛和一只鸡
- **THEN** 这一帧有 2 次绘制、2 个实例；牛那个实例用的皮在图集里的位置，和模组列表只有 `incontrol` 时一样

## MODIFIED Requirements

### Requirement: 登记模型层和渲染器

模组 SHALL 能登记模型层（照 `EntityRenderersEvent.RegisterLayerDefinitions.registerLayerDefinition`，层的名字是 `模型 id#层名`）和实体渲染器（照 `RegisterRenderers.registerEntityRenderer`，带幼体模型的照 `AgeableMobRenderer`）。同一个层、同一个类型登记两次，后一次盖掉前一次。客户端加载时为每个渲染器建模型：要的层没登记、层里的零件多于 255 个时启动 SHALL 失败，报错里有层的名字和类型全名。注册了类型却没有渲染器的，写一条含类型全名的警告，这种生物不画。不建客户端的测试里，登记了这些的模组照常能启动。

#### Scenario: 登记了就画得出

- **WHEN** 测试模组给 `critter` 登记一个只有 1 个方块零件的层和用它的渲染器；画一帧，世界里有一只 `critter` 成体
- **THEN** 这一帧多 1 次绘制，画 6 个面，1 个实例

#### Scenario: 幼体用幼体的层

- **WHEN** 渲染器的成体模型用 1 个方块的层、幼体模型用 2 个方块的层；画一帧，世界里有一只幼体
- **THEN** 这一帧画的是 12 个面的那个模型

#### Scenario: 后登记的盖掉先登记的

- **WHEN** 测试模组用同一个层名先登记 1 个方块的定义，再登记 3 个方块的定义
- **THEN** 加载出来这个层有 18 个面

#### Scenario: 要的层没登记

- **WHEN** `critter` 的渲染器要层 `rmc_test_e:critter#main`，没有模组登记它
- **THEN** 客户端加载失败，报错里有 `rmc_test_e:critter#main` 和 `rmc_test_e:critter`

#### Scenario: 没有渲染器的类型

- **WHEN** 测试模组注册了 `critter` 却没有登记渲染器；加载，画一帧，世界里有一只 `critter`
- **THEN** 加载成功，日志里有一条警告，里面有 `rmc_test_e:critter`；这一帧没有为它绘制

#### Scenario: 不建客户端时不受影响

- **WHEN** 只建事件总线、不加载客户端，模组列表里有登记了层和渲染器的测试模组
- **THEN** 启动成功
