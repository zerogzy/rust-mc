# mod-fluids Specification

## Purpose

模组登记自己的流体类型、流体、流体方块和桶：在世界里照水那样流，用桶倒和舀，玩家在里面照类型移动，用自己登记的贴图和颜色画，随存档。照 NeoForge 26.3 的 `FluidType`、`BaseFlowingFluid`、`LiquidBlock`、`BucketItem`。

## Requirements

### Requirement: 流体的登记

模组 SHALL 能登记流体类型、流体（一次登记源和流动两个 id）、流体方块和桶，名字、属性和默认值照 NeoForge 26.3 的 `FluidType.Properties` 和 `BaseFlowingFluid.Properties`。登记的属性 SHALL 都能从注册表查到。重名、同一种流体登记第二个方块或桶、数值不合法时，启动 SHALL 报错，报错里有出问题的 id。加了流体模组以后，原有方块、物品的编号 SHALL NOT 变。

测试流体（模组 `rmc_test_fluid`）：`syrup` 每格降 2 级、流速 10 刻、不能成源、不能游泳、自带移动（水平速度每刻乘 0.4）；`spring` 像水、能成源、流速 5 刻；`glue` 全用默认值、没有桶。

#### Scenario: 默认值

- **WHEN** 装上 `rmc_test_fluid`，查 `rmc_test_fluid:glue`
- **THEN** 找坡看 4 格、每格降 1 级、爆炸抗性 1、流速 5 刻；类型的密度是 1000、温度 300、粘度 1000、亮度 0、推力系数 0.014，能游泳、能推人、不像水、不能成源

#### Scenario: 源和流动两个 id

- **WHEN** 查 `rmc_test_fluid:syrup` 和 `rmc_test_fluid:flowing_syrup`
- **THEN** 两个查到同一种流体，前一个是源，后一个不是；方块是 `rmc_test_fluid:syrup`，桶是 `rmc_test_fluid:syrup_bucket`

#### Scenario: 重名报错

- **WHEN** 一个模组登记两种流体，源的路径都是 `dup`
- **THEN** 启动报错，报错里含有这个 id

#### Scenario: 数值不合法报错

- **WHEN** 分别登记亮度 16、粘度 -1 的流体类型，每格降 0 级、流速 0 刻的流体
- **THEN** 四次启动都报错，报错里含有出问题的 id

#### Scenario: 第二个桶报错

- **WHEN** 给同一种流体登记两个桶
- **THEN** 启动报错，报错里含有第二个桶的 id

#### Scenario: 原有编号不变

- **WHEN** 分别建不带模组和带 `rmc_test_fluid` 的注册表
- **THEN** 不带模组时的每个方块状态、每个物品，在两份里编号和名字都相同

### Requirement: 模组流体在世界里流

登记的流体 SHALL 照 26.3 `FlowingFluid` 流动，用自己的流速、每格降级、找坡距离和能不能成源：先往下流，平地上往四周流、每格降级，降到 0 停；附近有坑时只往坑那边流；源没了以后退掉。两种不同的流体 SHALL 互不当成同一种，水平方向互不顶掉，从上面流下来的把下面别的流体顶掉。水和岩浆的行为 SHALL 和加入这个能力之前逐刻相同。

#### Scenario: 流到头会停

- **WHEN** 平地上放一格 `syrup` 源，过 200 刻
- **THEN** 正东方向第 1、2、3 格的量是 6、4、2，第 4 格是空气；再过 100 刻不变

#### Scenario: 流速

- **WHEN** 平地上倒出一格 `syrup` 源
- **THEN** 第 9 刻结束时旁边还是空气，第 11 刻结束时旁边有 `syrup`

#### Scenario: 往坑里流

- **WHEN** 平地上放一格 `syrup` 源，正东第 2 格的地面挖掉
- **THEN** 过 100 刻以后正东第 1 格有 `syrup`，正西、正南、正北第 1 格是空气

#### Scenario: 往下落

- **WHEN** 空中放一格 `syrup` 源，下面 5 格都是空气，再下面是石头
- **THEN** 过 200 刻以后下面 5 格都是下落的 `syrup`，最底下那格的四周有 `syrup`

#### Scenario: 源没了会退掉

- **WHEN** `syrup` 在平地上流开以后把源换成空气，过 300 刻
- **THEN** 附近没有 `syrup`

#### Scenario: 能成源的生成新的源

- **WHEN** 石头地面上相隔一格放两格 `spring` 源，另一处同样放两格 `syrup` 源，过 100 刻
- **THEN** 两格 `spring` 中间那格是源，两格 `syrup` 中间那格不是源

#### Scenario: 水平方向不顶掉水

- **WHEN** 平地上一格 `syrup` 源旁边隔一格放一格水源，过 200 刻
- **THEN** 水源还是水源，`syrup` 源还是 `syrup` 源，没有生成别的方块

#### Scenario: 从上面顶掉水

- **WHEN** 一格四面和底都是石头的水源，正上方放一格 `syrup` 源，过 100 刻
- **THEN** 原来水源那格是 `syrup`

#### Scenario: 冲掉草

- **WHEN** 平地上 `syrup` 源旁边有一株矮草，过 50 刻
- **THEN** 矮草那格是 `syrup`

#### Scenario: 水和岩浆照旧

- **WHEN** 在同一块有坑、有台阶的地形上放水源和岩浆源，各走 300 刻
- **THEN** 每 10 刻一次的全部方块状态和改动前的代码算出来的一样

### Requirement: 桶

模组流体的桶 SHALL 照 26.3 `BucketItem`：右键方块，在点到的面外面那格倒出源，生存模式手里换成空桶，创造模式不变；空桶右键源 SHALL 舀起来换成那种流体的桶，流动的舀不起来。倒的声音用流体类型登记的，没登记时是 `item.bucket.empty`；舀的声音没登记时 SHALL NOT 出声。模组流体 SHALL NOT 灌进含水方块。没有桶的流体，源 SHALL 被拿掉、手里还是空桶。发射器里的空桶 SHALL 能舀；装着模组流体的桶 SHALL 当普通物品吐出去。

#### Scenario: 倒出来

- **WHEN** 生存玩家拿 `syrup_bucket` 右键石头顶面
- **THEN** 上面那格是 `syrup` 源，手里是 `minecraft:bucket`，有一次登记的倒出声音

#### Scenario: 舀回来

- **WHEN** 生存玩家拿空桶右键一格 `syrup` 源
- **THEN** 那格是空气，手里是 `rmc_test_fluid:syrup_bucket`

#### Scenario: 流动的舀不起来

- **WHEN** 生存玩家拿空桶对着一格流动的 `syrup` 右键，视线上没有源
- **THEN** 那格还是 `syrup`，手里还是空桶

#### Scenario: 创造模式

- **WHEN** 创造玩家拿 `syrup_bucket` 右键石头顶面
- **THEN** 上面那格是 `syrup` 源，手里还是 `syrup_bucket`

#### Scenario: 不灌进含水方块

- **WHEN** 拿 `syrup_bucket` 右键一个下半的石头台阶的顶面
- **THEN** 台阶没有变，它上面那格是 `syrup` 源

#### Scenario: 没有桶的流体

- **WHEN** 生存玩家拿空桶右键一格 `glue` 源
- **THEN** 那格是空气，手里还是空桶

#### Scenario: 发射器

- **WHEN** 一个装着空桶的发射器对着 `syrup` 源触发一次，另一个装着 `syrup_bucket` 的发射器对着空气触发一次
- **THEN** 第一个里面是 `syrup_bucket`、那格是空气；第二个前面还是空气，掉出一个 `syrup_bucket`

### Requirement: 玩家在模组流体里的移动

玩家在模组流体里 SHALL 照 NeoForge 26.3 移动：登记了 `move` 的走它自己的；没登记而 `isWaterLike` 的走水的移动；两样都没有的，脚在里面时没有移动。`canSwim` 的流体里 SHALL 能疾跑游泳，不能的 SHALL NOT。流动的流体 SHALL 按 `motionScale` 推人，`canPushEntity` 为假时不推。飞行的玩家不受影响。

#### Scenario: 自带的减速

- **WHEN** 玩家站在两格深的 `syrup` 里按住前进 40 刻，另一次在空地上同样走 40 刻
- **THEN** 在 `syrup` 里走的距离大于 0，小于空地上的三分之一

#### Scenario: 默认的动不了

- **WHEN** 玩家脚在 `glue` 里按住前进 20 刻
- **THEN** 玩家的位置没有变

#### Scenario: 像水的能游泳

- **WHEN** 玩家整个人在 `spring` 里，疾跑着按住前进 10 刻
- **THEN** 玩家在游泳；同样的动作放在水里，10 刻以后的位置和速度与 `spring` 里相同

#### Scenario: 不能游泳的

- **WHEN** 玩家整个人在 `syrup` 里，疾跑着按住前进 10 刻
- **THEN** 玩家没有在游泳

#### Scenario: 被推着走

- **WHEN** 玩家不按键站在往东流的 `spring` 里 20 刻
- **THEN** 玩家往东移动了

### Requirement: 模组流体的画面

模组 SHALL 能给流体登记静止、流动、隔玻璃（可以没有）三张贴图和一个颜色（照 `RegisterFluidModelsEvent`、`FluidModel`），贴图从 jar 读，颜色乘在贴图上。流体面的形状、动画、半透明 SHALL 和水一样。没登记的 SHALL 画成缺失贴图并写一条警告；同一种流体登记两次 SHALL 在启动时报错。水和岩浆的画面 SHALL NOT 变。

#### Scenario: 用登记的贴图和颜色

- **WHEN** 装着 `rmc_test_fluid` 烘焙材质
- **THEN** `syrup` 的静止、流动层分别是登记的贴图所在的层，颜色是登记的颜色

#### Scenario: 没登记的画成缺失贴图

- **WHEN** 装着 `rmc_test_fluid` 烘焙材质，`glue` 没有登记画面
- **THEN** `glue` 的静止、流动层都是缺失贴图的层，日志里有一条含 `rmc_test_fluid:glue` 的警告

#### Scenario: 重复登记报错

- **WHEN** 一个模组给同一种流体登记两次画面
- **THEN** 启动报错，报错里含有流体的 id

#### Scenario: 网格里分得清

- **WHEN** 一个区段里有互不相邻的一格水、一格岩浆、一格 `syrup` 源
- **THEN** 三格各出 6 个朝外的面，`syrup` 的面上读出的流体编号是 `syrup` 的，水和岩浆的面和没有模组时一样

#### Scenario: 不同流体之间有面

- **WHEN** 一格 `syrup` 源和一格水源紧挨着
- **THEN** 两格相邻的那一面，两边各出一个面

### Requirement: 模组流体的存档

模组流体 SHALL 按普通方块状态存进存档，读回来状态不变、没走完的计划刻接着走。没装流体模组时存的存档，装上以后 SHALL 读出同样的内容。

#### Scenario: 存了再读

- **WHEN** `syrup` 流到一半时存档、读档，再走到停
- **THEN** 读出来的每一格和存之前一样，停下来以后和没存过档的一样

#### Scenario: 旧存档

- **WHEN** 不带模组时存一段有水、岩浆和石头的区块，装上 `rmc_test_fluid` 以后读
- **THEN** 每一格和存之前是同一个方块状态
