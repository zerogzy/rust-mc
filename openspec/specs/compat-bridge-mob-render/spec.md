# compat-bridge-mob-render Specification

## Purpose

走兼容桥的模组生物怎么画：jar 里的模型层定义怎么变成引擎的模型、jar 里的渲染器每帧怎么取状态、选贴图、摆姿势，出错时怎么处理。

## Requirements

### Requirement: 模型层

`EntityRenderersEvent.RegisterLayerDefinitions` 里登记的层 SHALL 成为引擎的模型层：层名相同，零件树、每个零件的姿势、方块（贴图位置、原点、大小、镜像）和贴图宽高照 Java 的 `LayerDefinition`。`LayerDefinition.apply(MeshTransformer)` SHALL 在 Java 里算完再交给引擎；`BabyModelTransform` 的结果 SHALL 和引擎的 `BabyModelTransform` 一样。

#### Scenario: 一个层

- **WHEN** 测试模组登记层 `rmc_test_mobs:hopper#main`：根下面 `body`（`texOffs(0, 0).addBox(-2, -4, -2, 4, 4, 4)`，`PartPose.offset(0, 20, 0)`）和 `head`（`texOffs(0, 8).mirror().addBox(-1, -2, -1, 2, 2, 2)`，`offsetAndRotation(0, 14, 0, 0.5, 0, 0)`），贴图 32×16
- **THEN** 引擎里有这个层，烘焙出来两个零件、12 个面，`head` 的初始姿势是 y 14、xRot 0.5，那个方块是镜像的

#### Scenario: 幼年的层

- **WHEN** 第二个层是第一个 `apply(new BabyModelTransform(Set.of("head")))`
- **THEN** 它烘焙出来的各零件姿势和缩放，与引擎对同一份定义用 `BabyModelTransform::new(&["head"])` 的结果逐项相同

### Requirement: 渲染器

`EntityRenderersEvent.RegisterRenderers` 里给类型登记的渲染器 SHALL 成为引擎里这个类型的渲染器：构造函数里 `context.bakeLayer` 要的层 SHALL 是这个渲染器的模型；`AgeableMobRenderer` SHALL 成年用成年的模型、幼年用幼年的。要的层没登记时 SHALL 报错，带层名和类型全名。这个模组 jar 里 `textures/entity/` 下的贴图 SHALL 都声明给引擎。

#### Scenario: 成年和幼年的模型

- **WHEN** `hopper` 的渲染器是 `AgeableMobRenderer`，成年模型用 `main` 层，幼年模型用幼年层；各画一只成年的、一只幼年的
- **THEN** 成年那只用的是 `main` 层的面，幼年那只用的是幼年层的面

#### Scenario: 层没登记

- **WHEN** 渲染器的构造函数要一个没登记的层
- **THEN** 加载报错，错误里有层名和类型全名

### Requirement: 每帧

画一只走桥的生物 SHALL 进一次 JVM：把引擎的渲染状态（幼年、走路动画的位置和速度、头的左右角和俯仰、存在几刻）填进 Java 的渲染状态，依次调渲染器的 `extractRenderState`、`getTextureLocation` 和模型的 `setupAnim`，零件的姿势和贴图名回到引擎。`setupAnim` 之前零件 SHALL 是初始姿势。副本还没建的那只（还没走过一刻、或者没有任何每刻回调）SHALL 在画它的时候建；建不出来的这一帧 SHALL 不画。

#### Scenario: 动画

- **WHEN** `hopper` 模型的 `setupAnim` 是 `head.xRot = state.xRot * 0.017453292F; body.yRot = Mth.cos(state.walkAnimationPos) * state.walkAnimationSpeed`，渲染状态里俯仰 30、走路位置 0、速度 0.5
- **THEN** 引擎这一帧 `head` 的 xRot 约 0.5236，`body` 的 yRot 是 0.5

#### Scenario: 每帧从初始姿势算

- **WHEN** 接着用俯仰 0、速度 0 再画一帧
- **THEN** `head` 的 xRot 是 0，不带上一帧的值

#### Scenario: 取副本的字段

- **WHEN** `hopper` 渲染器的 `extractRenderState` 把副本的实例字段 `hops` 放进渲染状态，`setupAnim` 里 `body.y = 初始 y - state.hops`，副本的 `hops` 是 3
- **THEN** 这一帧 `body` 的 y 比初始少 3

#### Scenario: 贴图

- **WHEN** `hopper` 渲染器的 `getTextureLocation` 幼年返回 `rmc_test_mobs:textures/entity/hopper_baby.png`，否则 `…/hopper.png`
- **THEN** 两张贴图都声明过；成年那一帧用前一张以外的那张，幼年那一帧用 `hopper_baby.png`

#### Scenario: 渲染回调抛异常

- **WHEN** 打开开关让 `setupAnim` 抛异常，画 3 帧
- **THEN** 这只这 3 帧没有画出来，日志里错误只有一条，带类型全名
