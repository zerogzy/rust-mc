# mod-entity-ai Specification

## Purpose

模组生物的行为和数据：照 26.3 的 `Goal`、`GoalSelector` 选行为和目标，常用的原版 Goal，实体自己的字段和附件，属性和修饰符，以及 Waddles 企鹅的接法。原有 23 种生物的行为不变。

## Requirements

### Requirement: Goal 选择器

模组类型的生物 SHALL 由行为选择器驱动，语义照 26.3 `GoalSelector`：优先级数字小的先；两条 Goal 占同一个标志（移动、看、跳、目标）时，只有优先级数字更小、而且对方可以打断时才换下对方；每条 Goal 按 `canUse` → `start` → `tick`…… → `canContinueToUse` 为假 → `stop` 走。节拍照 `Mob.serverAiStep`：每 2 刻完整走一次，标了每刻更新的 Goal 每刻 `tick`。引擎原有的种类和登记了 `Wild` 的类型不走这里，行为 SHALL 不受它影响。身体跟着头转，所有种类 SHALL 照 26.3 `BodyRotationControl`。

#### Scenario: 优先级高的换下低的

- **WHEN** 测试生物有两条自己写的 Goal 都占移动标志：优先级 5 的 `canUse` 总是真，优先级 2 的在第 10 刻起 `canUse` 为真；世界走 20 刻
- **THEN** 优先级 5 的先 `start`，之后被 `stop` 一次，优先级 2 的 `start` 一次；记录里 `stop` 在后一个 `start` 之前

#### Scenario: 低的换不下高的

- **WHEN** 优先级 2 的 Goal 占着移动标志一直在跑，优先级 5 的同标志 Goal `canUse` 总是真；世界走 20 刻
- **THEN** 优先级 5 的一次也没有 `start`

#### Scenario: 不能打断的不被换下

- **WHEN** 优先级 5 的 Goal 声明不能打断、正在跑，优先级 2 的同标志 Goal `canUse` 总是真；世界走 20 刻
- **THEN** 优先级 5 的没有被 `stop`，优先级 2 的一次也没有 `start`

#### Scenario: 标志不同的同时跑

- **WHEN** 一条占移动标志、一条占看标志的 Goal，`canUse` 都总是真；世界走 10 刻
- **THEN** 两条都 `start` 了一次，都没有 `stop`

#### Scenario: 不能继续就停

- **WHEN** 一条 Goal 的 `canUse` 只在第一次是真，`canContinueToUse` 在 `tick` 了 3 次以后为假；世界走 30 刻
- **THEN** 它恰好 `start` 1 次、`tick` 3 次、`stop` 1 次

#### Scenario: 每刻更新的和隔刻更新的

- **WHEN** 两条标志不同、一直在跑的 Goal，一条标了每刻更新，一条没标；世界走 40 刻
- **THEN** 标了的 `tick` 39～40 次，没标的 `tick` 20～21 次

#### Scenario: 禁用标志

- **WHEN** 一条占移动标志的 Goal 正在跑，另一条 Goal 在 `tick` 里把移动标志禁用；世界再走 4 刻
- **THEN** 占移动标志的那条被 `stop`，之后不再 `start`

#### Scenario: 原有生物不受影响

- **WHEN** 同一个种子、没有装模组的世界里放牛、狼、鸡各一只，走 400 刻，和记下的位置、朝向、血量对照；另放一头站着不动的牛，头转到离身体 50 度，之后头不动
- **THEN** 三只的位置、朝向、血量和记下的完全一样；站着的牛，头转过去以后的 13 刻里身体不动，第 14 刻头离身体 45 度，之后每刻少 7.5 度，第 20 刻对齐，头一直没动

### Requirement: 模组自己写的 Goal

模组 SHALL 能写自己的 Goal 类、登记到实体类的行为选择器或目标选择器，和内置的 Goal 混用。每只生物 SHALL 有自己的一份 Goal 状态。Goal 里 SHALL 能：读这只生物和周围的方块、取随机数、走到某处、看向某处、找附近的实体、设目标、打目标、读写实体字段和附件、加去属性修饰符、交出命令。

#### Scenario: 走到指定的地方

- **WHEN** 测试生物的 Goal 在 `start` 里要求以速度倍数 1.0 走到 8 格外的平地；世界走 200 刻
- **THEN** 它离那个点不到 1 格，`navigation_done` 为真

#### Scenario: 交出命令

- **WHEN** 测试生物的 Goal 在 `start` 里交出“把脚下那格换成 `minecraft:gold_block`”的命令，命令执行完
- **THEN** 那一格是金块

#### Scenario: 每只各有一份状态

- **WHEN** 两只同类型的测试生物，Goal 在自己的结构体里数 `tick` 次数、写进实体字段；第二只晚 20 刻放进世界；再走 20 刻
- **THEN** 两只字段里的次数不同，第一只的比第二只的多 9～11

#### Scenario: 不认得的 Goal 写警告

- **WHEN** 实体类型登记了 `Goal::Other("LeapAtTargetGoal")`
- **THEN** 启动成功，有一条警告同时含类型全名和 `LeapAtTargetGoal`

### Requirement: 目标选择

模组类型 SHALL 能登记目标选择器的 Goal（照 `targetSelector`）。`NearestAttackableTargetGoal` SHALL 在跟随范围内找最近的、看得见的、打得着的那种实体当目标；玩家是创造或旁观模式时打不着。`HurtByTargetGoal` SHALL 把刚打了它的实体当目标，能忽略指定的种类，能叫上附近的同类。目标死了、离开跟随范围、或者 60 刻看不见时 SHALL 放弃。

#### Scenario: 盯上附近的生存玩家

- **WHEN** 跟随范围 16 的 `stalker` 在平地上离生存模式玩家 10 格；世界走 40 刻
- **THEN** 它的目标是玩家

#### Scenario: 不盯创造模式的玩家

- **WHEN** 同上，玩家是创造模式；世界走 100 刻
- **THEN** 它没有目标

#### Scenario: 太远看不上

- **WHEN** `stalker` 离生存模式玩家 24 格；世界走 40 刻
- **THEN** 它没有目标

#### Scenario: 隔着墙看不见

- **WHEN** `stalker` 离生存模式玩家 6 格，中间隔着 4 格高、41 格宽的石墙；世界走 40 刻
- **THEN** 它没有目标

#### Scenario: 被打了还手

- **WHEN** 一只只登记了 `HurtByTargetGoal` 的测试生物被 `stalker` 打掉 1 点血；世界走 4 刻
- **THEN** 它的目标是那只 `stalker`

#### Scenario: 忽略的种类不还手

- **WHEN** 同上，但 `HurtByTargetGoal` 忽略 `rmc_test_ai:stalker`；世界走 20 刻
- **THEN** 它没有目标

#### Scenario: 叫上同类

- **WHEN** 两只登记了会叫同伴的 `HurtByTargetGoal` 的同类相距 5 格，一只被生存模式玩家打了一下；世界走 4 刻
- **THEN** 两只的目标都是玩家

### Requirement: 近战攻击

`MeleeAttackGoal` SHALL 照 26.3：有目标时走过去，进了攻击范围（自己的碰撞箱水平外扩约 0.83 格后碰到对方）而且看得见时打一下，一直在打时两下之间至少隔 20 刻（停下再重新开始时冷却清零，照原版 `start`）；伤害是攻击伤害属性的值。打中玩家 SHALL 走玩家的受伤流程（护甲、无敌时间、击退都算）。

#### Scenario: 追上来打玩家

- **WHEN** 攻击伤害 3 的 `stalker` 在平地上离站着不动的生存模式玩家 10 格；世界走 200 刻
- **THEN** 玩家被打了至少一下，每一下的伤害是 3，原因是被 `rmc_test_ai:stalker` 打的

#### Scenario: 两下至少隔 20 刻

- **WHEN** `stalker` 站在玩家身边一直打；世界走 200 刻，记下每次打中的刻
- **THEN** 相邻两次至少隔 20 刻，次数至少 5 次

#### Scenario: 打别的生物

- **WHEN** 目标是 `coward` 的测试生物（攻击伤害 3）追上一只被围住、跑不掉的满血 `coward`
- **THEN** `coward` 掉了 3 点血

#### Scenario: 玩家变成创造模式就停手

- **WHEN** `stalker` 正在追玩家，玩家变成创造模式；世界走 10 刻
- **THEN** 它没有目标，不再打玩家

### Requirement: 躲开和张望

`AvoidEntityGoal` SHALL 照 26.3：要躲的实体进到给定距离内就往反方向走，7 格以内用快的速度倍数，否则用慢的；要躲的种类引擎里没有时，启动 SHALL 写警告，这条 Goal 不起作用、不影响别的。`LookAtPlayerGoal` 和 `RandomLookAroundGoal` SHALL 照 26.3 的概率和时长起作用。

#### Scenario: 躲开

- **WHEN** 躲 `stalker`、距离 8、速度倍数 1.0 和 1.4 的 `coward` 离一只按住不动的 `stalker` 4 格；世界走 100 刻
- **THEN** 走的过程中离得不到 7 格时速度倍数是 1.4；结束时离 `stalker` 超过 7 格

#### Scenario: 够远就不躲

- **WHEN** 同上，但相距 14 格，`coward` 只登记了 `AvoidEntityGoal`；世界走 100 刻
- **THEN** `coward` 没有动过

#### Scenario: 看玩家

- **WHEN** 只登记了 `LookAtPlayerGoal(8)` 的测试生物背对 4 格外的玩家；世界走 600 刻
- **THEN** 至少有一刻它的头朝向和正对玩家的方向差不到 10 度

#### Scenario: 四处张望

- **WHEN** 只登记了 `RandomLookAroundGoal` 的测试生物；世界走 600 刻
- **THEN** 它的头朝向变过，位置没变

### Requirement: 实体的字段

模组实体类型 SHALL 能声明自己的字段（一个模组定义的结构体，每只生物一份，进世界时就有默认值）。字段 SHALL 能在 Goal、每刻更新里读写，能从只读的生物上读到。给了存、读方法的 SHALL 随存档，没给的 SHALL 每次读档回到默认值。客户端填渲染状态时 SHALL 能读到这只生物的字段，并把模组自己的值放进渲染状态给模型用。

#### Scenario: 默认值

- **WHEN** 字段结构体默认值是 `charge = 7` 的 `tinker` 刚放进世界，还没走过一刻
- **THEN** 从它身上读到的 `charge` 是 7

#### Scenario: 存档读回

- **WHEN** `tinker` 的 `charge` 改成 42，世界存档再读回
- **THEN** 读回来的那只 `charge` 是 42；没有给存法的字段 `scratch` 回到默认值 0

#### Scenario: 旧存档能读

- **WHEN** 读一份没有这几个新字段的生物记录
- **THEN** 生物正常放进世界，`charge` 是默认值 7

#### Scenario: 渲染状态读得到

- **WHEN** `tinker` 的 `charge` 是 42，它的渲染器把 `charge` 放进渲染状态；画一帧
- **THEN** 模型的 `setup_anim` 收到的渲染状态里 `charge` 是 42

### Requirement: 生物上的附件

数据附件 SHALL 能挂在任何一只生物上（原有种类和模组类型都行），用现有的设附件命令写，从生物上读。标了随存档的附件 SHALL 随生物存档；读档时认不得的附件 SHALL 写警告后跳过。

#### Scenario: 写了读得到

- **WHEN** 处理器对一只牛交出“把附件 `rmc_test_a:counter` 设成 5”的命令；世界走 1 刻
- **THEN** 从这头牛读到 5；另一头牛没有这个附件，读到默认值 0

#### Scenario: 随生物存档

- **WHEN** 牛身上有随存档的 `counter = 5` 和不随存档的 `scratch = 9`，世界存档再读回
- **THEN** 牛的 `counter` 是 5，没有 `scratch`

#### Scenario: 生物不在时丢掉

- **WHEN** 命令里的生物编号不存在；世界走 1 刻
- **THEN** 没有崩，别的生物身上没有多出附件

### Requirement: 属性和修饰符

生物的属性值 SHALL 照 26.3 `AttributeInstance.calculateValue` 算：基础值加全部“加”；再加上这个和乘每个“按基础值乘”；再逐个乘 1 加“按总值乘”；最后夹进这种属性的范围。同一个 id 再加一次 SHALL 换掉旧的。永久的修饰符 SHALL 随存档，临时的 SHALL NOT。模组 SHALL 能用命令给任何一只生物加去修饰符。攻击伤害、护甲、护甲韧性、击退抗性、跟随范围、最大生命、移动速度 SHALL 起作用。

#### Scenario: 三种算法的先后

- **WHEN** 攻击伤害基础值 4，加上“加 2”“按基础值乘 0.5”“按总值乘 1.0”三个修饰符
- **THEN** 攻击伤害是 18

#### Scenario: 夹进范围

- **WHEN** 护甲基础值 20，加上“加 100”
- **THEN** 护甲是 30

#### Scenario: 同一个 id 换掉

- **WHEN** 同一个 id 先“加 2”再“加 5”，攻击伤害基础值 4
- **THEN** 攻击伤害是 9；去掉这个 id 后是 4

#### Scenario: 攻击伤害加了打得更疼

- **WHEN** 攻击伤害 3 的 `stalker` 加上“加 4”，打中玩家
- **THEN** 这一下的伤害是 7

#### Scenario: 护甲减伤

- **WHEN** 护甲 20、韧性 0 的 `brute` 被玩家打 10 点伤害
- **THEN** 掉 4 点血（护甲按 `CombatRules` 是 20 − 10 ÷ 2 = 15，减 60%）；受 10 点摔落伤害时掉 10 点

#### Scenario: 击退抗性

- **WHEN** 击退抗性 1 的 `brute` 和击退抗性 0 的 `stalker` 各被玩家从同一侧打一下，击退 0.4
- **THEN** `brute` 的水平速度没有变，`stalker` 的水平速度变了

#### Scenario: 跟随范围

- **WHEN** 跟随范围 16 的 `stalker` 离生存模式玩家 24 格，加上“加 16”的跟随范围修饰符；世界走 40 刻
- **THEN** 它的目标是玩家

#### Scenario: 永久的存、临时的不存

- **WHEN** 一头牛加上永久的“最大生命加 10”和临时的“护甲加 5”，世界存档再读回
- **THEN** 读回来的牛血量上限是 20，护甲是 0

### Requirement: Waddles 企鹅接上 Goal 和字段

企鹅 SHALL 照 Waddles 0.15.0 的字节码：`registerGoals` 的 10 条 Goal 都由选择器按 jar 的优先级和参数跑；挑落脚点时脚下在 `waddles:penguin_spawnable_blocks` 标签里的权重是 10；字段 `rotationFlipper`、`moveFlipper` 和 `aiStep` 照抄，渲染状态的 `rotationFlipper` 取自字段。现行 `waddles` 规格的场景 SHALL 都还成立。

#### Scenario: 十条 Goal 都在

- **WHEN** 启动后看企鹅的行为选择器
- **THEN** 优先级和类名依次是 0 `FloatGoal`、1 `PanicGoal`、2 `PanicGoal`、3 `BreedGoal`、4 `AvoidEntityGoal`、5 `TemptGoal`、6 `FollowParentGoal`、7 `RandomStrollGoal`、8 `LookAtPlayerGoal`、10 `RandomLookAroundGoal`

#### Scenario: 逃跑压过引诱

- **WHEN** 生存模式玩家拿着鳕鱼，成体企鹅正在跟过来，玩家打它一下；世界走 2 刻
- **THEN** 企鹅在逃跑，速度倍数 1.5

#### Scenario: 鳍的字段照 jar 是 0

- **WHEN** 企鹅来回走了 200 刻
- **THEN** 字段 `rotationFlipper` 是 0、`moveFlipper` 是假，渲染状态里的 `rotationFlipper` 是 0

#### Scenario: 渲染状态取自字段

- **WHEN** 测试里把一只企鹅的 `moveFlipper` 改成真，让它走 20 刻，画一帧
- **THEN** `rotationFlipper` 大于 0，渲染状态里的值和字段一样，两只鳍的角度和 `rotationFlipper` 为 0 时不同

### Requirement: 给引擎自带行为的动物加行为

模组 SHALL 能登记 `AnimalExt`，给不跑 Goal 的动物加行为：每局世界建一份，状态放在它自己里面。引擎 SHALL 在固定的时机调它：世界每刻开头、每只每刻、想事情时的四处（长大之后、逃跑之前、求偶之后、闲逛之前）、判断躲多远、右键、生下来、吃完草、死了算掉落、鸡到时候下蛋。想事情时返回"在忙" SHALL 让这一刻后面的行为都不做。它改的方块、掉的东西 SHALL 先记下，动物都走完以后再落到世界上。没有登记时引擎的动物 SHALL 和没有这个接口时一样。

#### Scenario: 在忙就不做后面的

- **WHEN** 测试模组在"闲逛之前"对羊返回"在忙"，对猪返回"不忙"，各放一只过 1000 刻
- **THEN** 羊没有挪过地方，猪走动过

#### Scenario: 躲多远

- **WHEN** 测试模组说牛躲 6 格以内的玩家，生存模式的玩家站在牛 4 格外，过 100 刻
- **THEN** 牛跑到了 6 格以外；不登记时它没有逃

#### Scenario: 右键接过去

- **WHEN** 测试模组对着牛的右键返回"用掉一个"，玩家拿小麦右键牛
- **THEN** 小麦少一个，牛没有进入求偶；拿别的动物试时照引擎的来

#### Scenario: 每局世界一份

- **WHEN** 测试模组数自己被调了几刻，过 10 刻，换一个世界，再过 3 刻
- **THEN** 新世界里数到 3

### Requirement: 整个行为自己来的动物

`Wild` SHALL 能带 `brain`：有它的类型每次想事情整个交给模组的函数，引擎的动物行为 MUST NOT 再跑；走路、找路、飞用引擎的方法。

#### Scenario: 只听模组的

- **WHEN** 测试模组登记的动物 `brain` 只往东走，生存模式的玩家在它东边打它一下，过 100 刻
- **THEN** 它一直往东，没有逃

### Requirement: 会开门的寻路

实体类 SHALL 能登记"会开门"和"要找多远"（照 `PathNavigation.setCanOpenDoors`、`setRequiredPathLength`）。会开门的把标签 `#minecraft:mob_interactable_doors` 里、手能开的门当成走得过去，走到时打开，走过去以后关上；有同种的正要从这扇门过时 SHALL NOT 关（照 `InteractWithDoor`）。没登记的生物寻路 SHALL 不变。

#### Scenario: 穿过关着的木门

- **WHEN** 会开门的测试生物和目标之间是一堵墙，墙上有一扇关着的橡木门
- **THEN** 它走到了目标，路上门开过，走到以后门是关着的

#### Scenario: 铁门过不去

- **WHEN** 同样的墙，门是关着的铁门
- **THEN** 它没有走到目标，门一直关着

#### Scenario: 不会开门的

- **WHEN** 同样的墙和橡木门，换成没登记会开门的测试生物
- **THEN** 它没有走到目标，门一直关着

#### Scenario: 后面还有同伴

- **WHEN** 两只会开门的同种生物一前一后穿过同一扇门
- **THEN** 两只都走到了目标，后一只过门的时候门没有关上过

#### Scenario: 找得够远

- **WHEN** 登记了要找 48 格远的生物，目标在绕过一堵长墙、路长 45 格的地方
- **THEN** 找到的路到得了目标

### Requirement: 玩家走了就不追

玩家离开世界时，正在打他的生物 SHALL 停下手上的 Goal、忘掉他是目标和打过自己的人；以后用同一个编号进来的玩家 SHALL NOT 因此挨打。

#### Scenario: 编号给了下一个人

- **WHEN** 登记了 `HurtByTargetGoal` 的测试生物正在还手，打它的玩家走了，另一个玩家用同一个编号站在旁边；世界走 20 刻
- **THEN** 它一直没有目标

### Requirement: 有 Brain 的生物哪里走得

登记了 `Brain` 的生物找路 SHALL 照原版的 `WalkNodeEvaluator`、`PathType`：不在铁轨上的不走上铁轨；火和着火的方块上走得过去，代价 16；水里、水边、火和仙人掌旁边代价 8；身子占几格高按现在的碰撞箱算。别的生物寻路 SHALL 不变。

#### Scenario: 不走上铁轨

- **WHEN** 屋子唯一的出口地上铺着铁轨，会开门的测试生物要去外面
- **THEN** 找到的路到不了目标；同样的出口没有铁轨时到得了

#### Scenario: 绕开仙人掌

- **WHEN** 平地上一株仙人掌长在直路中间
- **THEN** 找到的路到得了目标，不经过紧挨着仙人掌的八格

#### Scenario: 小的钻矮洞

- **WHEN** 屋子唯一的出口只有 1 格高
- **THEN** 幼体找到的路到得了外面的目标，成体的到不了

### Requirement: 能打谁由实体类说

实体类 SHALL 能登记能不能打某种对方（照 `LivingEntity.canAttack`）。说不能的，挑目标、挨打还手、正在打的时候 SHALL 都不算它；没登记的照原来。

#### Scenario: 不打玩家的

- **WHEN** 一只登记了不打玩家的生物挨了生存模式玩家的打，旁边同种类、没登记的也挨了一下
- **THEN** 前一只不还手，后一只去打玩家

### Requirement: 撞着东西时跳不跳

在地上走的生物顶着东西时，SHALL 只在这东西高得迈不上去、跳一下又过得去时才跳；迈得上去的直接迈，跳了也过不去的（高墙、栅栏）不跳。贴着侧墙走时，前面有一格高的台阶 SHALL 照样上得去。斜着碰到墙、还能顺着墙往前的，SHALL 接着走，不当成走不动；正对着墙顶住 100 刻的（`PathNavigation.doStuckDetection`）算走不动，停下。

#### Scenario: 高墙

- **WHEN** 铁傀儡、僵尸各自朝一堵三格高的墙后面一直走
- **THEN** 走到墙跟前以后一直踩着地，不跳

#### Scenario: 一格高的台阶

- **WHEN** 僵尸、铁傀儡各自朝一格高的台阶上面走；另一只僵尸贴着侧墙走上同样的台阶
- **THEN** 三只都上去了；僵尸是跳上去的，铁傀儡是迈上去的

#### Scenario: 顺着墙走

- **WHEN** 铁傀儡、僵尸各自斜着朝墙后面 40 格远的地方走，再各自正对着墙走
- **THEN** 斜着的碰到墙以后顺着墙接着往前，160 刻里走出 12 格以上、没有停下；正对着的约 100 刻以后停下

### Requirement: 打死一只时问打的那一方

实体类 SHALL 能登记 `killed_entity`，照 26.3 `Entity.killedEntity`：它打死别的生物时、掉东西之前调，返回假时死的那只不掉东西。回调里 SHALL 能把死的那只变成别的生物，并选要不要带上装备。

#### Scenario: 打死就变

- **WHEN** 测试模组的生物打死一只，回调把死的变成另一种、不带装备，返回假；另一次返回真、什么都不做
- **THEN** 前一次原地是满血的另一种，手上是空的，没有掉东西，死的那只没了；后一次照常死、照常掉
