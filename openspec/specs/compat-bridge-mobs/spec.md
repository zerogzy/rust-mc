# compat-bridge-mobs Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 里的生物（`Mob` 的子类）：类型和属性怎么注册、原版 Goal 怎么对到引擎的、模组自己写的 Goal 和每刻回调怎么跑、Java 里的副本什么时候建和清、存档、出错时怎么处理。

## Requirements

### Requirement: 生物类型和属性

jar 里 `Mob` 子类的 `EntityType` SHALL 注册成引擎的实体类型：全名、分类、尺寸、眼高、跟踪范围、更新间隔、`canSpawnFarFromPlayer` 照 `EntityType.Builder` 写的。`EntityAttributeCreationEvent` 里给它的 `AttributeSupplier` SHALL 成为它的属性；引擎没有的属性 SHALL 写一条警告后跳过。没有给属性的类型照引擎现有的规矩报错。

#### Scenario: 类型的各项

- **WHEN** 测试模组注册 `rmc_test_mobs:hopper`：`CREATURE`、`sized(0.5, 0.75)`、`eyeHeight(0.6)`、`clientTrackingRange(10)`
- **THEN** 引擎的类型表里有 `rmc_test_mobs:hopper`，宽 0.5、高 0.75、眼高 0.6、跟踪范围 10

#### Scenario: 属性

- **WHEN** 它的属性是 `Animal.createAnimalAttributes().add(Attributes.MAX_HEALTH, 6.0).add(Attributes.MOVEMENT_SPEED, 0.3)`
- **THEN** 放出来的一只最大生命是 6、移动速度是 0.3，其余属性和引擎的 `AttributeSupplier::animal()` 一样

#### Scenario: 原型造不出来

- **WHEN** 另一个类型的构造函数抛异常
- **THEN** 这个类型没有注册，日志里有一条带类型全名的错误，同一个 jar 的 `hopper` 照常可用

### Requirement: Java 副本

每只走桥的生物 SHALL 在 Java 里有一个它的类的实例，第一次要进 Java 时建。每次为它进 Java 之前 SHALL 把引擎这边的编号、位置、上一刻的位置、朝向、是不是幼年、生命、进世界几刻填进去。生物没了以后副本 SHALL 清掉。世界里没有走桥的生物时每刻 SHALL 不为生物进 JVM。

#### Scenario: 副本看到引擎的值

- **WHEN** 一只 `hopper` 在 (3.5, 64, -2.5)，是幼年，它的 `aiStep` 把 `getX()`、`getZ()`、`isBaby()` 记到静态字段里，走一刻
- **THEN** 记下的是 3.5、-2.5、真

#### Scenario: 每只一个

- **WHEN** 放两只 `hopper`，各走 3 刻，`aiStep` 里给自己的实例字段加一
- **THEN** 两个副本的字段都是 3

#### Scenario: 没了就清掉

- **WHEN** 一只 `hopper` 走过一刻以后被移除，再走一刻
- **THEN** Java 里活着的副本数是 0

### Requirement: 存档

类重写了 `addAdditionalSaveData`、`readAdditionalSaveData` 的，存档时 SHALL 调前者把数据写进这只生物的存档，读档后第一次建副本时 SHALL 调后者读回来。没有重写的 SHALL 不为存档进 JVM。`SynchedEntityData` 里 `define` 的值 SHALL 能在副本里 `get`、`set`。

#### Scenario: 存了读回来

- **WHEN** `hopper` 把实例字段 `hops`（整数）写进存档、读回来；一只的 `hops` 是 5，存档、读档、走一刻
- **THEN** 新副本的 `hops` 是 5

#### Scenario: 同步数据

- **WHEN** `hopper` 在 `defineSynchedData` 里定义一个整数默认 7，`aiStep` 里读出来加一再写回去，走 2 刻
- **THEN** 读到的值是 9

### Requirement: 原版的 Goal 对到引擎的

`registerGoals` 里加的原版 Goal 类（`FloatGoal`、`PanicGoal`、`BreedGoal`、`AvoidEntityGoal`、`TemptGoal`、`FollowParentGoal`、`RandomStrollGoal`、`LookAtPlayerGoal`、`RandomLookAroundGoal`、`MeleeAttackGoal`、`NearestAttackableTargetGoal`、`HurtByTargetGoal`）SHALL 按优先级和构造参数登记成引擎的同名 Goal，跑的时候 SHALL 不进 JVM。引擎没有的原版 Goal 类 SHALL 登记成只有名字的一条，写警告。

#### Scenario: 清单

- **WHEN** `hopper` 的 `registerGoals` 加 `(0, FloatGoal)`、`(2, PanicGoal 1.25)`、`(5, TemptGoal 1.0, 小麦, false)`、`(7, LookAtPlayerGoal Player 6.0)`
- **THEN** 引擎里这个类型的 Goal 清单里有这四条，优先级和参数相同，引诱物品是 `wheat`

#### Scenario: 被打会逃

- **WHEN** 一只只有原版 Goal 的生物被玩家打一下，走 20 刻
- **THEN** 它离挨打的位置远了，这 20 刻里没有因为这些 Goal 进 JVM

### Requirement: 模组自己的 Goal

继承原版 Goal 类并重写了方法的 SHALL 这样跑：重写的方法进 JVM，里面的 `super` 调用得到引擎那条 Goal 的结果，没重写的方法走引擎那条。直接继承 `Goal` 的 SHALL 全部方法进 JVM，`getFlags` 的标志起作用。每只生物 SHALL 有自己的一套 Java Goal 对象。

#### Scenario: 重写 canUse 加条件

- **WHEN** 测试模组的 `scaredy` 的一条 Goal 继承 `PanicGoal`，`canUse` 是 `mob.isBaby() && super.canUse()`；成年的一只被打一下，幼年的一只被打一下，各走 20 刻
- **THEN** 成年的没有因为这条逃（这条的 `start` 次数是 0），幼年的逃了

#### Scenario: 直接继承 Goal

- **WHEN** 测试模组的 `jumper` 的一条 Goal 直接继承 `Goal`：`canUse` 在进世界 10 刻以后是真，`start` 里让它跳、把计数加一，`canContinueToUse` 是假
- **THEN** 走 9 刻计数是 0，再走几刻计数大于 0，它离过地

#### Scenario: 导航

- **WHEN** 一条直接继承 `Goal` 的在 `start` 里调 `mob.getNavigation().moveTo(x + 4, y, z, 1.0)`，平地上走 60 刻
- **THEN** 它沿 x 走了至少 2 格

### Requirement: 每刻回调

类重写了 `aiStep` 的 SHALL 每刻调一次，`super.aiStep()` 不做事。重写了 `getWalkTargetValue` 的 SHALL 在引擎给落脚点打分时调，拿到的 `LevelReader` 能读那一格和周围的方块状态；`super` SHALL 得到引擎 `Animal` 的分数。重写了 `shouldDropLoot` 的 SHALL 在死的时候调。

#### Scenario: aiStep 每刻一次

- **WHEN** 一只 `hopper` 走 5 刻
- **THEN** 它的 `aiStep` 被调了 5 次

#### Scenario: 落脚点

- **WHEN** `hopper` 的 `getWalkTargetValue` 是"脚下是石头 10，否则 super"，对一个脚下是石头的点和一个脚下是草方块的点打分
- **THEN** 都是 10（后一个是 `Animal` 给草方块的 10）；脚下是沙子、亮度满的点是 `Animal` 按亮度给的值

#### Scenario: 不掉东西

- **WHEN** `hopper` 的 `shouldDropLoot` 返回假，杀死一只
- **THEN** 没有掉落物

### Requirement: 注册时问一遍的东西

`isFood` SHALL 在注册时对 Java 知道的每种物品问一次，是的成为这个类型的食物。`getAmbientSound` SHALL 在成年、幼年两种状态下各问一次，`getHurtSound`、`getDeathSound` 各问一次，成为这个类型的叫声。`getDefaultDimensions` SHALL 在幼年状态下问一次，成为幼年的尺寸。重写了引擎不会调的方法的类 SHALL 在启动时写一条列出这些方法的警告。

#### Scenario: 食物

- **WHEN** `hopper` 的 `isFood` 是 `stack.is(Items.WHEAT)`
- **THEN** 这个类型的食物是 `wheat` 一种

#### Scenario: 幼年尺寸

- **WHEN** `hopper` 的 `getDefaultDimensions` 在幼年时返回类型尺寸 `scale(0.5).withEyeHeight(0.3)`
- **THEN** 幼年的一只宽 0.25、高 0.375、眼高 0.3

#### Scenario: 引擎不调的重写

- **WHEN** `hopper` 重写了 `getBreedOffspring`
- **THEN** 启动日志里有一条警告，带类名和 `getBreedOffspring`

### Requirement: 出错

Java 回调抛异常时 SHALL 写一条带类型全名和方法名的错误，这一次按没重写处理，游戏接着跑；同一个类型同一个方法 SHALL 只写一次。

#### Scenario: aiStep 抛异常

- **WHEN** 打开测试模组的开关让 `hopper` 的 `aiStep` 抛异常，走 3 刻
- **THEN** 日志里这条错误只有一条，带 `rmc_test_mobs:hopper` 和 `aiStep`；这只生物还在

#### Scenario: canUse 抛异常

- **WHEN** 直接继承 `Goal` 的那条的 `canUse` 抛异常
- **THEN** 这条没有开始（`start` 次数是 0），别的 Goal 照常
