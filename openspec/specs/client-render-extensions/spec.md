# client-render-extensions Specification

## Purpose

模组在世界里画东西的客户端接口（照 NeoForge 26.3 的命名和语义）：第一人称画手之前的事件（`RenderHandEvent`）、玩家模型的层（`RenderLayer`）、姿势算完以后的后处理（`HumanoidModel#setupAnim` 的注入点）、世界里画方块、物品模型和生物的画图接口，以及给模组的渲染状态。

## Requirements

### Requirement: 画手之前的事件

照 NeoForge `RenderHandEvent`。第一人称要画手的每一帧，SHALL 先为主手、再为副手各触发一次。事件带：哪只手、进入时的变换（手的相机空间，含视角晃动和转头滞后）、部分刻、这只手里的物品、光照、玩家的渲染状态、世界画图接口。处理器取消以后，这只手原来的手臂和手持物品 SHALL 不画，处理器已经画的东西留着。不画手的时候（第三人称、旁观模式、睡觉）SHALL 不触发；拉着弓、弩时只画用着的那只手（照 `evaluateWhichHandsToRender`），另一只也不触发。处理器在这个事件里画的东西 SHALL 和手一样画在最前面，不被世界里的方块挡住。

#### Scenario: 先主手后副手

- **WHEN** 测试模组订阅并把收到的手记下来；生存模式、第一人称、两手空着，画一帧
- **THEN** 记录依次是主手、副手

#### Scenario: 不取消时和原来一样

- **WHEN** 测试模组订阅但什么都不做；主手拿着石头，画一帧
- **THEN** 这一帧手和手持物品的顶点，和没有模组订阅时逐个一样

#### Scenario: 取消以后不画手

- **WHEN** 处理器取消主手和副手的事件；两手空着，画一帧
- **THEN** 这一帧里没有手臂的顶点

#### Scenario: 取消以后自己画的留着

- **WHEN** 处理器取消主手的事件，并用事件给的变换画一个石头方块
- **THEN** 这一帧里有这个方块的顶点，都带"手"的标记；没有手臂的顶点

#### Scenario: 第三人称不触发

- **WHEN** 相机切到第三人称，画一帧
- **THEN** 处理器收到 0 次

#### Scenario: 旁观模式不触发

- **WHEN** 旁观模式、第一人称，画一帧
- **THEN** 处理器收到 0 次

### Requirement: 世界画图接口

画手事件和玩家模型的层 SHALL 通过同一个世界画图接口画，照 26.3 `SubmitNodeCollector` 的几种提交，每种都给模型矩阵（相对相机）和光照：方块状态的模型（模型的一个角在原点，占 0 到 1）；物品模型（给显示场合，照 `ItemDisplayContext`；模型以原点为中心）；实体。画的东西 SHALL 只在这一帧出现，不改世界。

#### Scenario: 画一个方块

- **WHEN** 玩家模型的层用"平移 (2, 0, 0)"的矩阵画一个石头方块，第三人称画一帧
- **THEN** 这一帧多出一个立方体的顶点，x 在 2 到 3 之间，y 和 z 在 0 到 1 之间；世界里那个位置的方块没有变

#### Scenario: 画物品模型

- **WHEN** 层用单位矩阵、显示场合 `NONE` 画石头的物品模型
- **THEN** 多出来的顶点 x、y、z 都在 -0.5 到 0.5 之间

#### Scenario: 层里画的不带手的标记

- **WHEN** 层里画一个石头方块
- **THEN** 这些顶点都不带"手"的标记

#### Scenario: 画实体

- **WHEN** 层用矩阵 M 画一只羊（一份从世界外面造出来的羊的数据）
- **THEN** 这一帧要画的动物里多一只羊，摆放矩阵是 M；世界里的动物数不变

### Requirement: 玩家模型的层

照 NeoForge `EntityRenderersEvent.AddLayers`、26.3 `RenderLayer.submit` 和 `AvatarRenderer.shouldRenderLayers`。模组 SHALL 能给玩家模型注册层（一个 id 加一个处理器）。每画一次世界里的玩家模型，各层 SHALL 在模型自己的部位和内置的附加物之后，按注册的先后各调用一次。层拿到：世界画图接口、进入时的变换（玩家模型的根）、光照、玩家的渲染状态、算好的姿势（只读）。旁观模式 SHALL 不调用。不画玩家模型时（第一人称）SHALL 不调用。层的 id 重复 SHALL 报错并停止启动，报错含那个 id。

#### Scenario: 第三人称调用一次

- **WHEN** 测试模组注册层 `rmc_test_a:mark` 并计数；生存模式、第三人称，画一帧
- **THEN** 计数是 1

#### Scenario: 层的先后

- **WHEN** 模组列表依次是 `rmc_test_a`、`rmc_test_b`；a 依次注册层 A1、A2，b 注册 B1；第三人称画一帧
- **THEN** 调用顺序是 A1、A2、B1

#### Scenario: 第一人称不调用

- **WHEN** 第一人称画一帧
- **THEN** 层被调用 0 次

#### Scenario: 旁观模式不调用

- **WHEN** 旁观模式、第三人称，画一帧
- **THEN** 层被调用 0 次

#### Scenario: 层的 id 重复

- **WHEN** 模组两次注册 id 是 `rmc_test_a:mark` 的层
- **THEN** 启动失败，报错里含有 `rmc_test_a:mark`

### Requirement: 玩家模型姿势的后处理

原版和 NeoForge 没有对应的事件；这是 Mixin 注入点 `HumanoidModel#setupAnim` 末尾的手工移植。模组 SHALL 能注册处理器，在玩家模型的姿势算完以后改头、身体、两臂、两腿的转角（`x_rot`、`y_rot`、`z_rot`，弧度）和位置。处理器拿到玩家的渲染状态。每次算玩家模型的姿势 SHALL 都调用，多个处理器按注册的先后。没有处理器时姿势 SHALL 和原来一样。

#### Scenario: 改右臂

- **WHEN** 处理器把右臂的 `x_rot` 设成 -1.0；玩家站着不动，算一次姿势
- **THEN** 右臂的 `x_rot` 是 -1.0，其余部位和没有处理器时一样

#### Scenario: 处理器的先后

- **WHEN** 处理器 A 把右臂的 `x_rot` 设成 -1.0，在它之后注册的 B 把右臂的 `x_rot` 加 0.5
- **THEN** 右臂的 `x_rot` 是 -0.5

#### Scenario: 没有处理器时不变

- **WHEN** 模组列表只有 `incontrol`；玩家走路、潜行、游泳各算一次姿势
- **THEN** 每次的结果和本变更之前逐个数一样

#### Scenario: 画出来的手臂跟着改

- **WHEN** 处理器把右臂的 `x_rot` 设成 -1.0；第三人称画一帧
- **THEN** 这一帧右臂的顶点，和直接用 `x_rot` 为 -1.0 的姿势画出来的逐个一样

### Requirement: 渲染时能读的玩家状态

画手事件、层和姿势处理器拿到的渲染状态 SHALL 有这几项，名字照 26.3 `HumanoidRenderState`：`is_crouching`、`is_fall_flying`、`is_visually_swimming`、`swim_amount`；以及只读的玩家数据，其中能读玩家身上的数据附件。

#### Scenario: 潜行

- **WHEN** 玩家潜行，第三人称画一帧，层记下 `is_crouching`
- **THEN** 是真；玩家站直以后再画一帧，是假

#### Scenario: 读到数据附件

- **WHEN** 测试模组注册一个玩家附件，玩家身上这个附件的值是 7；层里读它
- **THEN** 读到 7
