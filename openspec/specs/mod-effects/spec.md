# mod-effects Specification

## Purpose

模组注册状态效果（类别、颜色、加上 / 开始 / 每刻的回调、粒子和图标开关），给玩家和生物加、去效果并随存档；命令能延后执行、生成生物、爆炸、冻结。命名和语义照原版 26.3 的 `MobEffect`、`MobEffectInstance`、`Level.explode`、`EntityType.spawn`，试点是 Spooky Foods 吃完后的分支。

## Requirements

### Requirement: 注册状态效果

模组 SHALL 能在初始化时注册状态效果，给出路径、类别（有益、有害、中性，照 `MobEffectCategory`）、颜色和行为，得到以后加效果用的句柄。效果的 id 是 `<模组 id>:<路径>`，按 id 能找到它。同一个 id 注册两次、路径不合法时，启动 SHALL 失败，报错里有模组 id 和效果 id（或那段路径）。没有模组注册效果时，原有效果的名字、图标、好坏 SHALL 和原来一样。

#### Scenario: 注册后按 id 找得到

- **WHEN** 测试模组 `rmc_test_a` 注册了有害、颜色 `0xAA0000` 的效果 `bleeding`
- **THEN** 按名字 `rmc_test_a:bleeding` 能找到它，名字是 `rmc_test_a:bleeding`，类别是有害，颜色是 `0xAA0000`

#### Scenario: 同名注册两次启动失败

- **WHEN** 一个测试模组把路径 `twice` 注册了两次
- **THEN** 建事件总线返回错误，错误里有 `twice` 和模组 id

#### Scenario: 路径不合法启动失败

- **WHEN** 一个测试模组注册路径 `Bad Path`
- **THEN** 建事件总线返回错误，错误里有 `Bad Path` 和模组 id

### Requirement: 效果的每刻回调

照 `MobEffectInstance.tickServer`。身上有模组效果时，每刻 SHALL 先问行为这一刻要不要作用（给剩余刻数和等级），要的话调一次作用；作用返回假的，效果当场去掉；然后剩余刻数减 1，到 0 去掉。作用里 SHALL 能扣目标的血（魔法伤害）、加血、交出命令。第一次加上时 SHALL 调“加上”回调，每次加（包括已经有的）SHALL 调“开始”回调，先“加上”后“开始”。

#### Scenario: 每 10 刻扣一次血

- **WHEN** `bleeding` 的行为是剩余刻数能被 10 整除时扣 1 点血；满血 20 的生存玩家得到 `bleeding` 30 刻、等级 0，然后走 30 刻，期间没有别的伤害和回血
- **THEN** 玩家血量是 17，身上没有 `bleeding` 了

#### Scenario: 作用返回假就去掉

- **WHEN** 效果 `rmc_test_a:fuse` 每刻都作用，第一次作用就返回假；玩家得到它 100 刻，走 1 刻
- **THEN** 玩家身上没有 `rmc_test_a:fuse`，作用恰好被调了 1 次

#### Scenario: 加上和开始的回调

- **WHEN** 玩家先后两次得到 `bleeding`（第二次时第一次的还在）
- **THEN** “加上”被调 1 次，“开始”被调 2 次，第一次加时“加上”在“开始”前面

#### Scenario: 作用里交出命令

- **WHEN** 效果 `rmc_test_a:midas` 每刻作用时交出“把脚下那格换成 `minecraft:gold_block`”；站在石头上的玩家得到它 1 刻，走 2 刻
- **THEN** 玩家脚下那格是 `minecraft:gold_block`

### Requirement: 加效果的命令和开关

处理器 SHALL 能交出“给玩家加效果”的命令，带时长、等级、有没有粒子、有没有图标（照 `MobEffectInstance` 的 `visible`、`showIcon`）。已经有这种效果时照 `MobEffectInstance.update`：新等级更高的换掉时长和等级，等级一样的时长取大的，等级更低的时长和等级不变；两个开关总是换成新的。没有图标的效果 SHALL NOT 画在屏幕右上角，也不占位置。原有的加药水效果命令 SHALL 等于两个开关都开。去掉效果的命令对模组效果同样有效。

#### Scenario: 关掉图标就不画

- **WHEN** 玩家身上有急迫（开着图标）和速度（关掉图标）
- **THEN** 右上角只画急迫一个图标，位置和只有急迫时一样；速度照常生效

#### Scenario: 再加一次开关换成新的

- **WHEN** 玩家得到速度 200 刻等级 1、关掉粒子和图标，再得到速度 100 刻等级 0、都开着
- **THEN** 速度剩余 200 刻，等级 1，粒子和图标都开着

#### Scenario: 等级更高的换掉时长

- **WHEN** 玩家有 `bleeding` 200 刻等级 0，再得到 `bleeding` 50 刻等级 2
- **THEN** `bleeding` 剩余 50 刻，等级 2

#### Scenario: 去掉模组效果

- **WHEN** 玩家有 `bleeding` 200 刻，处理器交出去掉 `bleeding` 的命令
- **THEN** 玩家身上没有 `bleeding`

### Requirement: 图标和名字从模组 jar 读

模组效果的图标 SHALL 是 `assets/<命名空间>/textures/mob_effect/<路径>.png`，名字的翻译键 SHALL 是 `effect.<命名空间>.<路径>`，都从模组 jar 读。屏幕右上角：有益的排上面一排，有害和中性的模组效果排下面一排（照 `Hud` 按 `isBeneficial()` 分排）。

#### Scenario: 图标和翻译键的位置

- **WHEN** 查 `rmc_test_a:bleeding` 的图标和翻译键
- **THEN** 图标是 `rmc_test_a:mob_effect/bleeding`，翻译键是 `effect.rmc_test_a.bleeding`

#### Scenario: 从 jar 里读出图标和名字

- **WHEN** 一个临时的模组 jar 里有 `rmc_test_a` 的 `textures/mob_effect/bleeding.png` 和 `lang/zh_cn.json` 里的 `effect.rmc_test_a.bleeding`
- **THEN** 按图标的名字取得到这张贴图，像素和 jar 里的一样；按翻译键取到 json 里写的文字

#### Scenario: 中性的排下面

- **WHEN** 玩家身上有有益的急迫和中性的模组效果 `rmc_test_a:marked`
- **THEN** 急迫的图标在第一排，`marked` 的图标在第二排

### Requirement: 给生物加和去效果

处理器 SHALL 能交出“给编号是几的生物加效果”和“去掉它的某种效果”的命令，加的规则和开关同玩家。生物活着时效果每刻走一次，规则同玩家的每刻回调。原版的再生、中毒、速度、缓慢、抗性提升在生物身上 SHALL 起作用：再生和中毒的间隔、数值照原版，中毒不会打死；速度每级快 20%，缓慢每级慢 15%；抗性提升每级减伤 20%。编号对不上或者生物死了时什么都不发生。生物的效果 SHALL 随存档。

#### Scenario: 生物中毒掉血

- **WHEN** 给一头满血的牛加中毒 100 刻等级 0，走 100 刻，期间没有别的伤害
- **THEN** 牛的血量少了 4，中毒没了

#### Scenario: 中毒不会打死

- **WHEN** 给一只血量 2 的鸡加中毒 1000 刻等级 0，走 200 刻
- **THEN** 鸡还活着，血量是 1

#### Scenario: 模组效果在生物身上作用

- **WHEN** 给一头满血的牛加 `bleeding` 30 刻等级 0，走 30 刻
- **THEN** 牛扣过血，身上没有 `bleeding` 了；行为收到的目标是这头牛

#### Scenario: 去掉生物的效果

- **WHEN** 给牛加缓慢 200 刻，再交出去掉它的缓慢的命令
- **THEN** 牛身上没有缓慢

#### Scenario: 生物不在时没事

- **WHEN** 处理器交出给编号 99999 的生物加中毒的命令，世界里没有这个编号
- **THEN** 游戏照常，别的生物身上没有多出效果

### Requirement: 效果的存档

玩家和生物身上的模组效果、两个开关 SHALL 随存档保存，读回来一样。没有这些字段的旧存档 SHALL 照常能读：玩家的效果两个开关都算开，生物没有效果。存档里的效果这次启动没有注册时 SHALL 跳过它，其余照常读。

#### Scenario: 存了再读一样

- **WHEN** 玩家有 `bleeding` 200 刻等级 1（关掉图标）和速度 100 刻等级 0，一头牛有中毒 60 刻等级 0（关掉粒子）；存档再读回来
- **THEN** 玩家和牛身上的效果、剩余刻数、等级、开关都和存之前一样

#### Scenario: 旧存档照常能读

- **WHEN** 读一份没有新字段的玩家记录（带速度 100 刻等级 1）和生物记录
- **THEN** 玩家有速度 100 刻等级 1，粒子和图标都开着；生物没有效果

#### Scenario: 没注册的效果跳过

- **WHEN** 读一份玩家记录，效果里有 `gone_mod:thing` 和速度
- **THEN** 玩家只有速度，读档不报错

### Requirement: 虚弱

引擎 SHALL 有原版的虚弱效果（名字 `weakness`，有害）。身上有虚弱时，近战伤害每级减 4，和力量的加成一起在蓄力折算之前算，最低减到 0（照 `MobEffects.WEAKNESS` 对 `ATTACK_DAMAGE` 的修饰）。

#### Scenario: 虚弱减伤害

- **WHEN** 蓄满力、有虚弱等级 0 的玩家拿铁剑（6 点伤害）平砍一头牛
- **THEN** 牛掉 2 点血

#### Scenario: 空手打不出伤害

- **WHEN** 蓄满力、有虚弱等级 0 的玩家空手打一头牛
- **THEN** 牛的血量不变

### Requirement: 延后执行命令

处理器 SHALL 能交出“过若干刻再执行这些命令”的命令。延后 n 刻的 SHALL 在交出的那一刻之后第 n 刻执行，按交出的先后；n 小于等于 0 的在当刻执行。玩家在这期间死亡并重生的，里面的玩家命令 SHALL 丢掉，世界命令照常执行。延后的命令不存档，离开世界就没了。

#### Scenario: 过 80 刻才执行

- **WHEN** 交出“延后 80 刻给玩家加抗火 540 刻”
- **THEN** 走 79 刻时玩家没有抗火，走到第 80 刻时有

#### Scenario: 按交出的先后

- **WHEN** 同一刻先后交出两条延后 5 刻的命令，都换同一格方块：先换成石头，再换成金块
- **THEN** 5 刻后这一格是金块

#### Scenario: 重生后玩家命令丢掉

- **WHEN** 交出“延后 10 刻给玩家加速度，并把一格换成金块”，第 5 刻玩家死亡并重生，再走 10 刻
- **THEN** 重生后的玩家没有速度，那一格是金块

### Requirement: 生成生物的命令

处理器 SHALL 能交出“在某一格生成某种生物”的命令（照 `EntityType.spawn`，原因是 `MOB_SUMMONED`）：成年，站在这格底面的中心。放之前 SHALL 触发生物生成事件，原因是“召唤”；被取消就不出现。种类用实体 id 写，原有种类和模组注册的种类都认。引擎没有的种类 SHALL 每种只警告一次，什么都不出现，游戏照常。

#### Scenario: 生成一只鸡

- **WHEN** 处理器交出在 (3, 64, 3) 生成 `minecraft:chicken`，走 1 刻
- **THEN** 世界里多一只成年的鸡，出现的位置是 (3.5, 64, 3.5)

#### Scenario: 生成事件能取消

- **WHEN** 有处理器订阅了生物生成事件，记下原因并取消；交出生成 `minecraft:chicken` 的命令，走 1 刻
- **THEN** 记下的原因是“召唤”，世界里没有多出生物

#### Scenario: 引擎没有的种类

- **WHEN** 交出生成 `minecraft:warden` 的命令，走 1 刻
- **THEN** 世界里没有多出生物，游戏照常

### Requirement: 爆炸的命令

处理器 SHALL 能交出“在某处爆炸”的命令，带威力和对方块的影响（照 `Level.ExplosionInteraction`）。`TNT` 的和点着的 TNT 一样破坏方块、掉落全留；`BLOCK`、`MOB` 的破坏方块，掉落按 1/威力 的概率留下；`NONE` 不动方块。不管哪种，范围内的玩家和生物 SHALL 照现有爆炸的算法受伤、被推开。

#### Scenario: 炸掉方块

- **WHEN** 交出在草地上方爆炸、威力 4、`TNT` 的命令
- **THEN** 爆炸中心下面的泥土没了

#### Scenario: 不动方块的爆炸伤生物

- **WHEN** 一头牛站在爆炸中心旁 2 格，交出威力 4、`NONE` 的命令
- **THEN** 牛掉了血，周围的方块都没变

#### Scenario: 炸伤玩家

- **WHEN** 生存玩家脚下交出威力 2、`TNT` 的命令
- **THEN** 玩家掉了血

### Requirement: 冻结的命令

处理器 SHALL 能交出“把玩家的冻结刻数设成 n”的命令（照 `Entity.setTicksFrozen`），直接换掉原来的值，可以超过 140。之后照现有规则走：不碰细雪时每刻减 2，不低于 140 时每 40 刻扣 1 点冰冻伤害。

#### Scenario: 冻结 240 刻

- **WHEN** 不在细雪里的玩家冻结刻数是 0，处理器交出设成 240 的命令，走 10 刻
- **THEN** 冻结刻数是 220

#### Scenario: 设成 0 就解冻

- **WHEN** 玩家冻结刻数是 200，处理器交出设成 0 的命令
- **THEN** 冻结刻数是 0

### Requirement: Spooky Foods 吃完后的其余分支

`ls_spooky_foods` 的物品吃完时，jar 里过程类的其余分支 SHALL 照字节码执行：岩浆曲奇点燃 15 秒、80 刻后才加抗火；冰冻腐肉设冻结 240；泥巴面包加虚弱 700 刻等级 0；苦力怕蛋糕在玩家脚下爆炸，威力 2、`TNT`；幽匿牛排在玩家脚下放一个 `minecraft:sonic_boom` 粒子；七种食物按概率在玩家所在的格生成生物（末影蛋：末影人 40%、末影螨 20%；火球棒棒糖：烈焰人 20%；幻翼恶魂饮料：幻翼 20%；骨头汤：骷髅 20%；泥巴面包：蠹虫 10%；变质鸡肉碗：鸡 10%；幽匿牛排：监守者 4%）。其中引擎没有的生物不出现。

#### Scenario: 岩浆曲奇先着火后抗火

- **WHEN** 生存玩家吃完一个 `ls_spooky_foods:magma_cookie`
- **THEN** 当刻着火剩余刻数不少于 300，没有抗火；80 刻后有抗火，加上时是 540 刻等级 1

#### Scenario: 冰冻腐肉

- **WHEN** 冻结刻数是 0 的生存玩家吃完一个 `ls_spooky_foods:frozen_rotten_flesh`
- **THEN** 冻结刻数被设成 240，身上有抗性提升 340 刻等级 1

#### Scenario: 泥巴面包给虚弱

- **WHEN** 生存玩家吃完一个 `ls_spooky_foods:mud_bread`
- **THEN** 身上有虚弱，剩余 700 刻，等级 0

#### Scenario: 苦力怕蛋糕爆炸但炸不伤自己

- **WHEN** 站在泥土上、满血的生存玩家吃完一个 `ls_spooky_foods:creeper_cake`
- **THEN** 脚下有方块被炸掉，玩家血量不变（抗性提升等级 10 先加上）

#### Scenario: 幽匿牛排放音爆

- **WHEN** 生存玩家吃完一个 `ls_spooky_foods:sculk_steak`
- **THEN** 放出恰好一次 `minecraft:sonic_boom`，位置是玩家脚下，数量参数 0，速度 (0, 2, 0)

#### Scenario: 变质鸡肉碗一成概率出鸡

- **WHEN** 用固定的种子吃 1000 次 `ls_spooky_foods:spoiled_chicken_bowl`
- **THEN** 交出生成 `minecraft:chicken` 的次数在 60 到 140 之间，位置都是玩家所在的格

#### Scenario: 生成的种类和概率和字节码一致

- **WHEN** 逐个吃这七种食物各 1000 次
- **THEN** 每种食物交出的生物种类和测试里的对照表一致，次数和表里的概率相差不超过 5 个百分点；其余七种食物没有交出生成生物的命令

### Requirement: 效果带属性修饰符

`MobEffectProps::attribute_modifier` SHALL 给效果登记属性修饰符（照 26.3 `MobEffect.addAttributeModifier`）：有这个效果时玩家的属性加上数值乘（等级 + 1），效果没了 SHALL 去掉；换等级时按新等级算。

#### Scenario: 加上和去掉

- **WHEN** 给玩家加一个让方块交互距离加 3 的效果，再等它过去
- **THEN** 有效果时多够 3 格，没了以后和原来一样

### Requirement: 效果管脚下和潜行

模组效果 SHALL 能换掉脚下方块的速度系数，SHALL 能在玩家按下潜行的那一下改玩家自己的动作；客户端预测和服务端 SHALL 算得一样。效果 SHALL 能定属性修饰符每一级加多少、喝牛奶解不解得掉。

#### Scenario: 按下潜行

- **WHEN** 带着放屁效果的人在地上按下潜行；没有效果的人也按一下
- **THEN** 有效果的蹿离地面半格以上，没有的没动
