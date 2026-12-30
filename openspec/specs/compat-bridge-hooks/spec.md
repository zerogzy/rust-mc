# compat-bridge-hooks Specification

## Purpose

Java 模组经兼容桥重写的方块、物品、生物方法和受伤、死亡事件，接到引擎已有的钩子上，照原版 26.3 和 NeoForge 的时机和参数调；没重写的不进 JVM。引擎还没有钩子的记在归档变更 bridge-hooks 的 debt.md。

## Requirements

### Requirement: 没重写的不进 JVM

本规格列的每个方法，模组的类没有重写时，引擎 SHALL 照它自己的默认行为做，不进 JVM。重写了的方法抛异常时 SHALL 按没重写处理，同一个方块、物品、生物的同一个方法只写一次日志。

#### Scenario: 什么都没重写

- **WHEN** 测试模组的方块、物品、生物一个方法都没重写，玩家放下、踩、拆这个方块，拿着物品，生物走了 40 刻
- **THEN** 进 JVM 的次数不变

#### Scenario: 抛异常

- **WHEN** 方块的 `canSurvive` 每次都抛异常，玩家连放两次
- **THEN** 两次都放得下，日志里只有一条写着这个方块和 `canSurvive` 的错误

### Requirement: 能不能待在这里

方块重写的 `canSurvive` SHALL 在放下之前和 `updateShape` 里模组自己问的时候起作用，看得到那一格和周围的方块；门、楼梯、栅栏这些类的子类也一样。没重写的子类 SHALL 照原版那个类的判断，不因为它重写了别的方法而变。

#### Scenario: 悬空放不下

- **WHEN** 测试方块的 `canSurvive` 要求下面是实心的面，玩家对着一面墙的侧面放，下面是空气
- **THEN** 放不下，手里的数量不变；下面是石头时放得下

#### Scenario: 支撑没了

- **WHEN** 上面这个方块已经放下，`updateShape` 在 `canSurvive` 为假时返回空气，下面的石头被拆掉
- **THEN** 这个方块也没了

#### Scenario: 带比较器输出的门

- **WHEN** 测试模组的门重写了 `getAnalogOutputSignal`，没有重写 `canSurvive`，玩家把它放在空气上面
- **THEN** 放不下，和原版的门一样

### Requirement: 能不能被顶掉

方块重写的 `canBeReplaced` SHALL 在玩家对着它放方块时起作用，`BlockPlaceContext` 里手上的物品和是不是潜行是对的。重写的说了算，本来能被顶掉的方块说不能就 SHALL 不能。

#### Scenario: 叠层

- **WHEN** 测试方块的 `canBeReplaced` 在手里是它自己、没有潜行时为真，玩家拿着它、再拿着石头各点它一次
- **THEN** 前一次放在这一格里，后一次放在旁边一格

### Requirement: 玩家拆之前

方块重写的 `playerWillDestroy` SHALL 在玩家拆掉它、方块还在世界里的时候调一次，里面掉的东西、改的别的格子生效；创造模式也调；门、楼梯、栅栏这些类的子类也一样。

#### Scenario: 多掉一份

- **WHEN** 测试方块的 `playerWillDestroy` 在不是创造模式时 `popResource` 一根红石火把，生存模式的玩家拆掉它
- **THEN** 除了战利品表的，地上多一根红石火把；调的时候 `getBlockState` 还是这个方块

#### Scenario: 不是玩家拆的

- **WHEN** 同一个方块被爆炸毁掉
- **THEN** `playerWillDestroy` 没有被调

#### Scenario: 栅栏的子类

- **WHEN** 测试模组的栅栏重写了 `playerWillDestroy`，每次记一笔，玩家拆掉它
- **THEN** 记了一笔

### Requirement: 身子在方块里

实体每刻移动以后，身子碰着重写了 `entityInside` 的方块的格子，SHALL 对每一格调一次，带着那一格的位置；玩家和生物都调，栅栏这些类的子类也一样；飞着的玩家、`travel` 里没调 `super` 的、没有 AI 的、飞的生物 SHALL 也算，旁观的不算。里面 `Entity.hurt` 的伤害 SHALL 照那种伤害来源结算，无敌时间照算。按标签登记的模组，除了飞着的玩家也算以外 SHALL 和原来一样。

#### Scenario: 带刺的栅栏

- **WHEN** 测试模组的栅栏在 `entityInside` 里 `hurt(cactus(), 2.0F)`，生存模式的玩家和一头猪各贴着一根站 1 刻
- **THEN** 各掉 2 点血，回调里的位置是各自碰着的那一根；离开一格远以后不再掉

#### Scenario: 客户端先走一遍

- **WHEN** 客户端自己走的一刻里，玩家贴着同一根栅栏
- **THEN** 回调里 `level.isClientSide()` 是真，客户端的血不变

### Requirement: 踩上去和摔上去

玩家站在重写了 `stepOn` 的方块上，SHALL 每刻调一次，哪一格照原版的 `getOnPosLegacy`；摔到重写了 `fallOn` 的方块上，SHALL 调一次，带着摔的距离。

#### Scenario: 踩着

- **WHEN** 玩家在测试方块上站 10 刻，它的 `stepOn` 每次记一笔
- **THEN** 记了 10 笔，位置都是脚下那一格

#### Scenario: 摔上去

- **WHEN** 玩家从 5 格高摔到测试方块上，它的 `fallOn` 把自己换成石头
- **THEN** 调了一次，距离在 4.5 和 5.5 之间，那一格变成石头

### Requirement: 红石信号

方块重写的 `getSignal`、`getDirectSignal` SHALL 决定它从每个方向给出的弱、强信号，`isSignalSource` SHALL 决定红石线连不连它；门、楼梯、栅栏这些类的子类也一样。方向照 26.3：从问的那一格指向这一格。

#### Scenario: 点亮红石灯

- **WHEN** 测试方块在 `powered` 为真时 `getSignal` 返回 15，旁边是红石灯，把 `powered` 改成真、再改成假
- **THEN** 灯亮了，再灭

#### Scenario: 隔着一格的强信号

- **WHEN** 测试方块只朝下给强信号 15，下面是石头，石头旁边是红石灯
- **THEN** 灯亮；只重写了 `getSignal` 的同样摆，灯不亮

#### Scenario: 楼梯给信号

- **WHEN** 测试模组的楼梯 `isSignalSource` 为真、`getSignal` 返回 15，旁边是红石灯
- **THEN** 灯亮

### Requirement: 摆着时的动静

重写了 `animateTick` 的方块在玩家附近时，客户端 SHALL 照 `ClientLevel.doAnimateTick` 的机会调它，里面 `addParticle` 放的粒子、`playLocalSound` 放的声音 SHALL 出现在给的位置。服务端 SHALL 不调。

#### Scenario: 火苗

- **WHEN** 测试方块的 `animateTick` 在方块中心上方 0.2 格放一颗 `FLAME`、一颗 `SMOKE`
- **THEN** 每调一次多出这两颗粒子，位置对得上

### Requirement: 遮光用自己的形状

方块重写的 `useShapeForLightOcclusion` SHALL 按状态决定光是按整格还是按遮挡形状算。

#### Scenario: 屋顶

- **WHEN** 测试方块占下半格、`useShapeForLightOcclusion` 为真，盖在一格坑上面
- **THEN** 坑里的天空光和同样形状的原版下半砖盖着时一样

### Requirement: 按住使用的物品

`Item.use` 里调 `Player.startUsingItem` SHALL 让玩家开始按住使用，时长是重写的 `getUseDuration`；按住时每刻调 `onUseTick`，松开时调 `releaseUsing`，剩下的刻数照 26.3。时长是 0 的 SHALL 下一刻就用完、不调 `onUseTick`，负数的 SHALL 不开始（照 NeoForge）。吃得下的食物 SHALL 照引擎的吃法结算。

#### Scenario: 拉弓

- **WHEN** 测试物品的 `getUseDuration` 是 72000，玩家按住右键 20 刻后松开，`releaseUsing` 把用了的刻数写进日志、给玩家加速度效果
- **THEN** `onUseTick` 每刻一次，`releaseUsing` 一次，用了 20 刻，玩家身上有速度

#### Scenario: 用到头

- **WHEN** 时长是 10 刻，玩家一直按着
- **THEN** 10 刻后调 `finishUsingItem`，不调 `releaseUsing`

### Requirement: 按物品算的名字

重写的 `getName` 返回翻译键组件时，物品的名字 SHALL 按这一份物品算。返回别的组件时 SHALL 用默认的名字，并写一次日志。

#### Scenario: 随组件变的名字

- **WHEN** `getName` 按 `CUSTOM_DATA` 里的数返回两个不同的翻译键
- **THEN** 两份物品的名字不同

### Requirement: 生物的每刻和移动

生物重写的 `tick`、`customServerAiStep`、`travel` SHALL 每刻各调一次，先后照 26.3。`travel` 里调了 `super.travel` 的 SHALL 由引擎挪动，没调的 SHALL 不挪动，只按模组自己设的速度和位置来。

#### Scenario: 先后

- **WHEN** 测试生物的三个方法各记一笔，走 3 刻
- **THEN** 每刻都是 `customServerAiStep`、`travel`、`tick` 的 `super` 之后那一笔，共 9 笔

#### Scenario: 不许动

- **WHEN** `travel` 什么都不做，生物的目标是走到 8 格外
- **THEN** 40 刻后还在原地

### Requirement: 生物出生

自然生成、刷怪蛋、`summon` 放出的生物 SHALL 调一次重写的 `finalizeSpawn`，带着生成原因；从存档读回来的 SHALL 不调。

#### Scenario: 出生时定样子

- **WHEN** 测试生物的 `finalizeSpawn` 在原因是刷怪蛋时把自己的 `variant` 设成 3，用刷怪蛋放一只，存档再读回来
- **THEN** `variant` 是 3，`finalizeSpawn` 只调了一次

### Requirement: 右键生物

玩家右键生物，拴绳和命名牌没有用上时，SHALL 调重写的 `mobInteract`。返回的结果用掉了的，SHALL 不再使用手里的物品；`PASS` 的 SHALL 接着用手里的物品。引擎的喂食 SHALL 只在它调 `super.mobInteract` 时做，返回喂的结果。

#### Scenario: 用掉

- **WHEN** 测试生物的 `mobInteract` 在手里是木棍时返回 `SUCCESS` 并给自己加发光，玩家拿木棍、再拿小麦各点一次
- **THEN** 前一次发光；后一次走 `super`，它吃了小麦、进入求爱

### Requirement: 生物的声音

重写的 `getSoundVolume` SHALL 用在它的叫声、受伤声和死亡声上。重写的 `getVoicePitch`、`playStepSound` SHALL 在注册时在原型上问一次，得到音调的倍数和脚步声的名字。

#### Scenario: 小声

- **WHEN** `getSoundVolume` 是 0.4，`playStepSound` 放 `minecraft:entity.pig.step`，打它一下，让它走 4 格
- **THEN** 受伤声的音量是 0.4，脚步声是猪的

### Requirement: 受伤和死亡事件

`LivingIncomingDamageEvent` SHALL 在护甲之前发，能取消、能改伤害和无敌刻数；`LivingDamageEvent.Pre` SHALL 在扣血之前发，能改最后扣的；玩家和生物都发。取消 `LivingDeathEvent` 并给了大于 0 的血量的 SHALL 活下来，不掉东西。

#### Scenario: 取消伤害

- **WHEN** 监听取消了 `LivingIncomingDamageEvent`，猪和玩家各受一次 3 点伤害
- **THEN** 都不掉血，`LivingDamageEvent.Pre`、`Post` 都不发

#### Scenario: 改伤害

- **WHEN** 前一个事件把 3 改成 6，后一个再把它改成 2
- **THEN** 猪掉 2 点血，`Post` 里扣掉的是 2

#### Scenario: 不死

- **WHEN** `LivingDeathEvent` 的监听取消它并 `setHealth(4)`，玩家和猪各受到致命伤
- **THEN** 都活着，血是 4，地上没有东西

### Requirement: 收得到取消了的事件

同一个模组登记时说了 `receiveCanceled` 的监听，SHALL 收得到本模组前面的监听取消了的事件，还能改回不取消；没说的 SHALL 收不到。

#### Scenario: 改回来

- **WHEN** 同一个模组同一档的三个监听：甲取消，乙没说要收，丙说了要收、改回不取消
- **THEN** 甲、丙被调，乙没有，事件最后没有取消
