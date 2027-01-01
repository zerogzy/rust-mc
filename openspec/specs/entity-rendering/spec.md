# entity-rendering Specification

## Purpose

模组生物在客户端怎样画出来：模组登记模型层（零件、方块、初始姿势）和渲染器（渲染状态、选模型、`setupAnim`、贴图），贴图从模组 jar 读进生物图集，按 26.3 原版和 NeoForge 的名字和语义。没有模组登记时，原有生物的模型、图集和每一帧的画法都和原来一样。

## Requirements

### Requirement: 模型层定义

模组 SHALL 能照 26.3 的写法定义模型层：`MeshDefinition`、`PartDefinition.addOrReplaceChild(名字, CubeListBuilder, PartPose)`、`CubeListBuilder`（`create`、`texOffs`、`mirror`、`addBox(x, y, z, 宽, 高, 深)`）、`PartPose`（`ZERO`、`offset`、`rotation`、`offsetAndRotation`、`translated`、`scaled`）、`LayerDefinition.create(mesh, 贴图宽, 贴图高)` 和 `apply(变换)`、`BabyModelTransform(头部零件)`。烘焙结果照原版 `ModelPart`：零件的初始姿势是登记的 `PartPose`；每个方块 6 个面，UV 排布照 `ModelPart.Cube`；镜像的方块左右对调；同名零件后加的替换先加的。取不存在的子零件 SHALL 报错，报错里有零件的名字。

#### Scenario: 一个方块的 6 个面

- **WHEN** 层定义的贴图是 32×32，零件 `head` 是 `texOffs(0, 0).addBox(-2, -4, -2, 4, 4, 5)`，烘焙
- **THEN** `head` 有 6 个面；UV（像素）：y 最小的那面 (5,0)-(9,5)，y 最大的那面 (9,5)-(13,0)，x 最小的那面 (0,5)-(5,9)，z 最小的那面 (5,5)-(9,9)，x 最大的那面 (9,5)-(14,9)，z 最大的那面 (14,5)-(18,9)

#### Scenario: 镜像的方块

- **WHEN** 零件是 `texOffs(20, 10).mirror().addBox(0, 0, -1, 1, 7, 3)`，烘焙
- **THEN** x 最大的那面用 UV (20,13)-(23,20)，x 最小的那面用 (24,13)-(27,20)；不写 `mirror()` 时这两面用的 UV 对调

#### Scenario: 初始姿势和还原

- **WHEN** 零件的姿势是 `offsetAndRotation(2.5, 12, 0, 0, 0, -0.08726646)`；烘焙后把它的 y 改成 20、zRot 改成 1，再还原姿势
- **THEN** 烘焙出来时 x 是 2.5、y 是 12、z 是 0、zRot 是 −0.08726646、三个缩放都是 1；还原以后又是这些值

#### Scenario: 幼体变换

- **WHEN** 根下有 `head`（`offset(0, 12, 0)`）和 `body`（`offset(0, 12, 1)`），套上 `BabyModelTransform(["head"])`
- **THEN** `head` 的位置是 (0, 17, 2)、缩放 1；`body` 的位置是 (0, 18, 0.5)、三个缩放都是 0.5；两个零件的方块不变

#### Scenario: 同名零件后加的替换先加的

- **WHEN** 先加 `body`（一个 4×4×4 的方块），再用同样的名字加 `body`（一个 2×2×2 的方块）
- **THEN** 烘焙出来只有一个 `body`，它的方块是 2×2×2 的那个

#### Scenario: 取不存在的子零件

- **WHEN** 烘焙出来的根下没有 `nope`，取子零件 `nope`
- **THEN** 报错，报错里有 `nope`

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

### Requirement: 渲染状态和摆姿势

每帧对每只要画的模组生物，客户端 SHALL 先把模型零件还原成初始姿势，照 `LivingEntityRenderer.extractRenderState` 填渲染状态（身体朝向、头相对身体的左右角折到 ±180 度、俯仰、走路的位置和幅度、是不是幼体、存在了多少刻、死亡进度、要不要变红、缩放 1、自定义名字），再调模型的 `setup_anim`。零件的矩阵照 `ModelPart.translateAndRotate`：平移（像素除以 16）、按 Z、Y、X 的顺序转、缩放，子零件接在父零件后面。整只的摆放照 `LivingEntityRenderer.submit`，和原有生物一样：转到身体朝向、死亡时侧倒、上下翻转、下移 1.501 格；受伤和死亡时变红。

#### Scenario: 头的角度

- **WHEN** 一只模组生物身体朝向 90 度、头朝向 120 度、俯仰 10 度，上一刻也是这些值
- **THEN** 渲染状态里身体朝向是 90，头的左右角是 30，俯仰是 10

#### Scenario: 头的角度折到 ±180

- **WHEN** 身体朝向 170 度、头朝向 −170 度
- **THEN** 渲染状态里头的左右角是 20

#### Scenario: 走路的位置和幅度

- **WHEN** 一只模组生物走路的位置是 5.0，幅度这一刻和上一刻都是 0.5，画的是这一刻的终点（插值 1.0）
- **THEN** 渲染状态里走路的位置是 5.0，幅度是 0.5

#### Scenario: 幼体和变红

- **WHEN** 一只模组生物是幼体，刚被打了一下
- **THEN** 渲染状态里是幼体、要变红；它的实例带的红色和原有生物受伤时一样（0.3）

#### Scenario: 每帧先还原

- **WHEN** 模型的 `setup_anim` 每次把 `head` 的 y 加 1.5（`head` 的初始 y 是 12），连着画 3 帧
- **THEN** 第 3 帧算矩阵时 `head` 的 y 是 13.5

#### Scenario: 零件的矩阵

- **WHEN** 根下的零件在 `offset(0, 12, 0)`，`setup_anim` 把它的 xRot 设成 π/2
- **THEN** 零件里的点 (0, 0, 16)（像素）在模型空间里落在 (0, −4, 0)（像素），误差不超过 0.01

#### Scenario: 带缩放的零件

- **WHEN** 根下的零件位置是 (0, 18, 0.5)、三个缩放都是 0.5，没有旋转
- **THEN** 零件里的点 (0, 2, 0)（像素）在模型空间里落在 (0, 19, 0.5)（像素）

#### Scenario: 整只的摆放

- **WHEN** 一只活着的模组生物成体站在 (10, 64, 10)，身体朝向 0 度，相机在原点
- **THEN** 模型空间里 (0, 24, 0)（像素）这个点画在 (10, 64.001, 10)，(0, 0, 0) 画在 (10, 65.501, 10)，误差不超过 0.001

### Requirement: 贴图从模组 jar 读

渲染器 SHALL 声明它会用到的贴图（`命名空间:textures/….png`）。客户端加载时从这个命名空间的模组 jar 把它们读进生物图集，和原版动物的贴图拼在一起，互不重叠。每帧用哪一张由渲染器照 `getTextureLocation(渲染状态)` 回答。读不到的贴图（jar 不在、文件不在、解不开）SHALL 写一条含贴图名的警告，用紫黑格子代替，照常启动。回答了没声明过的贴图时，用声明的第一张，同一个名字只警告一次。

#### Scenario: 贴图进了图集

- **WHEN** 测试 jar 里的 `assets/rmc_test_e/textures/entity/critter.png` 是 32×32 的纯红图，渲染器声明并使用它；加载，画一帧有一只 `critter`
- **THEN** 图集宽还是 1024，这个实例用的皮在图集里那 32×32 的像素全是红的，和别的贴图都不重叠

#### Scenario: 按状态换贴图

- **WHEN** 渲染器声明了红、蓝两张贴图，成体回答红的、幼体回答蓝的；画一帧，有一只成体和一只幼体
- **THEN** 成体的实例指向红的那块，幼体的实例指向蓝的那块

#### Scenario: 读不到的贴图

- **WHEN** 渲染器声明了 `rmc_test_e:textures/entity/missing.png`，测试 jar 里没有这个文件
- **THEN** 加载成功，日志里有一条警告，里面有 `rmc_test_e:textures/entity/missing.png`；用它的实例指向一块紫黑格子

#### Scenario: 回答了没声明的贴图

- **WHEN** 渲染器只声明了红的那张，每帧却回答 `rmc_test_e:textures/entity/other.png`，连着画 3 帧
- **THEN** 3 帧的实例都指向红的那块；日志里含 `other.png` 的警告只有 1 条

### Requirement: 模组登记的不影响别的生物

没有模组登记模型层和渲染器时，客户端 SHALL 只加载原版的动物和内置的生物。有模组登记时，它没有登记渲染器的生物，模型、皮在图集里的位置和每帧的结果 SHALL 不变。

#### Scenario: 只有原版的动物和内置的生物

- **WHEN** 模组列表只有 `incontrol`，加载生物模型，画牛、鸡、老鼠、羊各一帧
- **THEN** 模型和图集与不给模组内容时加载的一样；牛、鸡、老鼠各 1 次绘制，羊连羊毛 2 次

#### Scenario: 原有生物一帧的结果

- **WHEN** 模组列表里有登记了层、渲染器和贴图的测试模组；画一帧，世界里只有一头牛和一只鸡
- **THEN** 这一帧有 2 次绘制、2 个实例；牛那个实例用的皮在图集里的位置，和模组列表只有 `incontrol` 时一样

### Requirement: 发亮的眼睛

渲染器 SHALL 能每帧回答一张眼睛贴图（照原版 `EyesLayer`）：身体照常画完以后，同一个模型、同一个姿势用这张贴图再画一遍，亮度按全亮算，不受周围光照影响。回答没有时只画身体。

#### Scenario: 有眼睛和没有眼睛的

- **WHEN** 装上 Better Animals Plus，画一只没驯服的野狼和一只驯服了的
- **THEN** 前一只画两遍，第二遍是全亮的眼睛；后一只只画一遍

### Requirement: 几层贴在一起的先后

渲染器给一只生物外加的几层 SHALL 照它提交的先后画：先画身体，再画第一层、第二层，后画的盖住贴在同一处的先画的，不管各层用的是哪个模型。

#### Scenario: 换了模型的那一层

- **WHEN** 画一个戴职业帽子的农民村民：衣服那一层用没有帽子的模型，职业和等级徽章用有帽子的模型
- **THEN** 依次画身体、衣服、职业、徽章；徽章看得见，没有被衣服盖住
