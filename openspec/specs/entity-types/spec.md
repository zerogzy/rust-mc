# entity-types Specification

## Purpose

模组通过统一接口登记实体类型的规则：类型和属性、实体类（Goal 换算成引擎的行为链、食物、幼体、掉落、叫声）、刷怪蛋和创造页、存档里的名字、自然生成的登记，名字和语义照 26.3 原版和 NeoForge。没有模组登记实体类型时，原有 23 种生物的编号、数值、行为、存档和自然生成名单都和原来一样。

## Requirements

### Requirement: 注册实体类型

模组在初始化时 SHALL 能注册实体类型，全名是 `<模组 id>:<路径>`，指明了别的命名空间时用那个（见 `content-registry`「模组的内容挂在自己的命名空间下」），写法照 `EntityType.Builder`：`of(实体类, 分类)`、`sized(宽, 高)`、`eye_height`、`client_tracking_range`、`update_interval`、`can_spawn_far_from_player`；不写尺寸时是 0.6×1.8。注册返回的键里有全名和种类编号，编号接在原有 8 种后面，按模组列表的顺序和注册的先后排。全名同时是这种生物的存档名和按名字查种类用的名字。路径不合法、同一个全名注册两次、和原有种类重名时启动 SHALL 失败，报错里有模组 id 和这个名字。

#### Scenario: 注册后按全名查得到

- **WHEN** 测试模组 `rmc_test_e` 注册 `critter`（分类 `Creature`，`sized(0.4, 0.95)`）
- **THEN** 按名字 `rmc_test_e:critter` 查到这个种类，它的存档名是 `rmc_test_e:critter`，宽 0.4 高 0.95；按 `critter` 查不到

#### Scenario: 编号接在原有的后面

- **WHEN** 测试模组先注册 `critter` 再注册 `beast`，模组列表里它前面没有别的模组注册实体类型
- **THEN** `critter` 的编号是 8，`beast` 是 9，生物种类一共 10 种

#### Scenario: 不写尺寸取默认值

- **WHEN** 测试模组注册一个类型，只写了分类
- **THEN** 这个种类宽 0.6 高 1.8

#### Scenario: 同名注册两次

- **WHEN** 测试模组把 `critter` 注册了两次
- **THEN** 启动失败，报错里有 `rmc_test_e:critter`

#### Scenario: 路径不合法

- **WHEN** 测试模组注册路径 `Bad Name`
- **THEN** 启动失败，报错里有 `rmc_test_e` 和 `Bad Name`

#### Scenario: 注册到原版的命名空间

- **WHEN** 测试模组指明 `minecraft` 注册 `critter`
- **THEN** 按 `minecraft:critter` 查到它，存档名是 `minecraft:critter`；群系名单里的 `minecraft:critter` 抽中时放的是它

#### Scenario: 和原有的种类重名

- **WHEN** 测试模组指明 `minecraft` 注册 `cow`
- **THEN** 启动失败，报错里有 `rmc_test_e` 和 `minecraft:cow`

### Requirement: 默认属性

模组 SHALL 给自己注册的每个实体类型登记默认属性，照 `EntityAttributeCreationEvent.put`。属性表照 `AttributeSupplier.Builder`：从 `Animal.createAnimalAttributes()` 起（最大生命 20、移动速度 0.7、跟随范围 16、引诱范围 10），再用 `add(属性, 值)` 改。引擎用其中的最大生命（生成时的血量、血量上限）和移动速度。类型没有登记属性、同一个类型登记两次时启动 SHALL 失败，报错里有类型的全名。

#### Scenario: 生成出来的血量和速度

- **WHEN** 测试类型的属性是"动物的默认值，最大生命改成 8，移动速度改成 0.16"，放一只
- **THEN** 这只的血量是 8，血量上限是 8，这个种类的速度是 0.16

#### Scenario: 不改时是默认值

- **WHEN** 测试类型的属性是动物的默认值，什么都没改，放一只
- **THEN** 这只的血量是 20，这个种类的速度是 0.7

#### Scenario: 没登记属性

- **WHEN** 测试模组注册了 `critter` 却没有给它登记属性
- **THEN** 启动失败，报错里有 `rmc_test_e:critter`

#### Scenario: 属性登记两次

- **WHEN** 测试模组给 `critter` 登记了两次属性
- **THEN** 启动失败，报错里有 `rmc_test_e:critter`

### Requirement: 实体类里的 Goal

模组 SHALL 能照原版 `Mob.registerGoals` 给实体类登记 Goal，优先级和参数照原版的类。引擎 SHALL 把下面几种换算成这种生物的行为：`PanicGoal(速度)` 是受惊逃跑的速度倍数，带条件的只在条件成立时用，几个都成立取优先级数字小的；`BreedGoal(速度)` 是走向配偶的速度；`TemptGoal(速度, 物品)` 是跟着拿这些物品的玩家走；`FollowParentGoal(速度)` 是幼体跟成体；`RandomStrollGoal(速度)` 是闲逛。`FloatGoal`、`LookAtPlayerGoal`、`RandomLookAroundGoal` 是引擎里动物固定有的，登记了不改变什么。换算不了的（如 `AvoidEntityGoal`）SHALL 在启动时写一条警告，警告里有类型全名和 Goal 的名字，不起作用。

#### Scenario: 受惊按登记的速度逃

- **WHEN** 测试类型登记了 `PanicGoal(1.5)`，一只成体被玩家打了一下、没死，过 1 刻
- **THEN** 它在逃跑，速度倍数是 1.5

#### Scenario: 带条件的逃跑优先

- **WHEN** 测试类型登记了优先级 1 的 `PanicGoal(2.0)`（条件：是幼体）和优先级 2 的 `PanicGoal(1.5)`；一只幼体和一只成体各被打了一下、没死，过 1 刻
- **THEN** 幼体逃跑的速度倍数是 2.0，成体是 1.5

#### Scenario: 跟着拿食物的玩家

- **WHEN** 测试类型（移动速度 0.25）登记了 `TemptGoal(1.0, [minecraft:cod])`，一只成体站在离玩家 6 格的平地上，玩家主手拿着鳕鱼，过 200 刻
- **THEN** 这 200 刻里它进入过跟随，跟随时的速度倍数是 1.0；最后它离玩家不到 3.5 格

#### Scenario: 手里不是那种物品就不跟

- **WHEN** 同上，但玩家主手拿的是木棍，过 200 刻
- **THEN** 这 200 刻里它没有进入过跟随

#### Scenario: 幼体跟成体

- **WHEN** 测试类型登记了 `FollowParentGoal(1.1)`，一只幼体离一只同类成体 8 格，玩家手里没有东西，过 20 刻
- **THEN** 幼体在跟随，速度倍数是 1.1

#### Scenario: 走向配偶的速度

- **WHEN** 测试类型登记了 `BreedGoal(0.8)`，两只成体相距 6 格、都在求偶，过 1 刻
- **THEN** 它们在求偶，走向对方的速度倍数是 0.8

#### Scenario: 换算不了的写警告

- **WHEN** 测试类型登记了 `AvoidEntityGoal(minecraft:polar_bear, 6.0, 1.0, 1.2)`，启动
- **THEN** 启动成功，日志里有一条警告，里面有 `rmc_test_e:critter` 和 `AvoidEntityGoal`

### Requirement: 动物的喂食和繁殖

实体类登记的食物（`Animal.isFood`）SHALL 和原有动物走同一套规则（照 `Animal.mobInteract`、`BreedGoal`）：玩家拿食物右键成体，消耗 1 个，它进入求偶 600 刻；两只求偶的同类凑在一起 60 刻生一只同类型的幼体，双亲之后 6000 刻不能再求偶；幼体出生时离长大还有 24000 刻，拿食物右键幼体让剩下的时间少一成。幼体的碰撞箱是类型尺寸乘实体类登记的幼体倍数（不写是 0.5）。

#### Scenario: 喂食进入求偶

- **WHEN** 测试类型的食物是 `minecraft:cod`；生存模式玩家主手拿 2 个鳕鱼，右键一只成体
- **THEN** 手里剩 1 个鳕鱼，它的求偶时间是 600 刻

#### Scenario: 不是食物

- **WHEN** 生存模式玩家主手拿 2 个木棍，右键同一种成体
- **THEN** 手里还是 2 个木棍，它没有进入求偶

#### Scenario: 繁殖出幼体

- **WHEN** 两只成体相距 2 格，各喂 1 个鳕鱼，过 200 刻
- **THEN** 世界里这种生物有 3 只，新的那只是幼体；两只成体都不在求偶，都还不能再求偶

#### Scenario: 喂幼体长得快

- **WHEN** 一只刚出生的幼体（离长大 24000 刻），玩家拿鳕鱼右键它一次
- **THEN** 它离长大还有 21600 刻，手里的鳕鱼少 1 个

#### Scenario: 幼体的碰撞箱

- **WHEN** 测试类型 `sized(0.4, 0.95)`，没写幼体倍数，放一只幼体
- **THEN** 它的碰撞箱宽 0.2 高 0.475

### Requirement: 刷怪蛋和物品页

模组 SHALL 能给实体类型注册刷怪蛋物品（照 `new SpawnEggItem(props.spawnEgg(类型))`），物品和类型的对应记在注册表里，不靠名字。对着方块用，在那一格放一只成体：先触发生物生成事件（原因是刷怪蛋），被取消就不放、不扣蛋；对着同类型的生物用，生一只幼体。模组 SHALL 能把物品加到原版的刷怪蛋物品页末尾（照 `BuildCreativeModeTabContentsEvent.accept`，页名 `minecraft:spawn_eggs`）；本变更只接了这一页，给别的页名时启动 SHALL 失败，报错里有页名。

#### Scenario: 用蛋放一只

- **WHEN** 测试模组给 `critter` 注册刷怪蛋 `critter_egg`；创造模式玩家拿着它对着草方块的顶面右键
- **THEN** 那一格上方多了一只 `rmc_test_e:critter` 的成体，不会自然消失

#### Scenario: 生成事件带着类型，能取消

- **WHEN** 测试模组订阅生物生成事件，遇到 `critter` 就取消；生存模式玩家拿 2 个 `critter_egg` 对着草方块右键
- **THEN** 处理器收到 1 次，种类是 `critter`、原因是刷怪蛋；没有生成，手里还是 2 个

#### Scenario: 蛋点在同类身上

- **WHEN** 生存模式玩家拿 2 个 `critter_egg` 右键一只 `critter` 成体
- **THEN** 多了一只 `critter` 幼体，手里剩 1 个

#### Scenario: 蛋点在别的种类身上

- **WHEN** 玩家拿 `critter_egg` 右键一头牛
- **THEN** 没有多出幼体，手里的蛋没少

#### Scenario: 在刷怪蛋物品页里

- **WHEN** 测试模组把 `critter_egg` 加到 `minecraft:spawn_eggs`
- **THEN** 刷怪蛋物品页的最后一个物品是 `rmc_test_e:critter_egg`，原来页里的物品和顺序不变

#### Scenario: 别的页名

- **WHEN** 测试模组把 `critter_egg` 加到 `minecraft:combat`
- **THEN** 启动失败，报错里有 `minecraft:combat`

### Requirement: 存档里的名字

模组生物存档时种类 SHALL 写类型的全名，读档时按全名找回类型；原有 8 种照旧写短名。存档格式不变。读到的名字没有对应的类型时（模组卸掉了），这些生物 SHALL 被丢掉，并写一条警告，警告里有这个名字和丢掉了几只；别的生物照常读回。

#### Scenario: 存全名、读得回

- **WHEN** 世界里有一只 `rmc_test_e:critter`（血量 5，幼体），存档再读档
- **THEN** 存档里它的种类是 `rmc_test_e:critter`；读回来的世界里有一只这个类型的幼体，血量 5，位置和存的时候一样

#### Scenario: 原有的照旧写短名

- **WHEN** 世界里有一头牛，存档
- **THEN** 存档里它的种类是 `cow`

#### Scenario: 模组卸掉以后

- **WHEN** 存档里有 2 只种类写着 `gone_mod:thing` 的生物和 1 头牛，读档
- **THEN** 读回来的世界里只有那头牛；日志里有一条警告，里面有 `gone_mod:thing` 和 2

### Requirement: 掉落

实体类登记"不掉落"（照 `shouldDropLoot` 返回 false）时，这种生物死亡 SHALL NOT 掉战利品；生物掉落事件照常触发，带的列表是空的，处理器加进去的东西照常掉出。本变更不读模组实体的战利品表：登记"要掉落"的类型同样什么都不掉，启动时写一条含类型全名的警告。

#### Scenario: 不掉落

- **WHEN** 测试类型登记不掉落，玩家杀死一只成体
- **THEN** 没有掉出任何物品

#### Scenario: 掉落事件照常触发

- **WHEN** 测试模组订阅生物掉落事件，往列表里加 1 个钻石；玩家杀死一只登记不掉落的成体
- **THEN** 处理器收到 1 次，种类是这个类型，收到时列表是空的；掉出 1 个钻石

#### Scenario: 要掉落的写警告

- **WHEN** 测试类型登记要掉落，启动
- **THEN** 启动成功，日志里有一条警告，里面有类型的全名和"战利品表"

### Requirement: 自然生成的登记

模组 SHALL 能登记群系修改器的类型（照 NeoForge `BIOME_MODIFIER_SERIALIZERS`）和生成位置规则（照 `RegisterSpawnPlacementsEvent.register`）。启动时引擎读各模组 jar 的 `data/<命名空间>/neoforge/biome_modifier/*.json`，按 `type` 交给登记的类型，由它回答哪些气候带加哪些生成项（类型、权重、一群几只）。有群系的世界（原版世界）里按真正的群系回答，见 `biome-spawns`；没有群系的世界用五个气候带代替，下面和本条的场景说的都是气候带：寒冷带带群系标签 `c:is_snowy`、`c:is_cold`，五个带都带 `c:is_overworld`，别的标签哪个带都没有；群系标签文件从 jar 的 `data/<命名空间>/tags/worldgen/biome/` 读。加的生成项排在这个气候带原有名单的后面，生成时还要过登记的位置规则。`type` 没人登记的文件 SHALL 写一条警告后跳过。

#### Scenario: 修改器加的生成项进了名单

- **WHEN** 测试模组登记修改器类型 `rmc_test_e:add`（给包含标签里的气候带加一项）；测试 jar 里的修改器文件写着类型 `rmc_test_e:critter`、权重 7、一群 2～3 只、包含 `#c:is_snowy`
- **THEN** 寒冷带的名单是原有 2 项后面多一项 `critter` 权重 7，它一群 2～3 只；另外四个气候带的名单不变

#### Scenario: 经过标签文件再指到群系标签

- **WHEN** 修改器文件的包含写 `#rmc_test_e:cold_places`，测试 jar 的 `data/rmc_test_e/tags/worldgen/biome/cold_places.json` 里是 `#c:is_snowy`
- **THEN** 寒冷带的名单多了这一项

#### Scenario: 位置规则不过就不生成

- **WHEN** `critter` 的位置规则是"脚下是草方块"；寒冷带的一块地表全是雪块，在这里放一群 `critter`
- **THEN** 一只也没有生成

#### Scenario: 位置规则过了就生成

- **WHEN** 同上，但地表是草方块，在这里放一群 `critter`
- **THEN** 生成了 2～3 只 `critter`，生物生成事件的原因是自然生成

#### Scenario: 没人登记的修改器类型

- **WHEN** 测试 jar 里有一个修改器文件，`type` 是 `nobody:thing`
- **THEN** 启动成功，日志里有一条警告，里面有 `nobody:thing` 和这个文件的路径；各气候带的名单不变

### Requirement: 叫声

实体类登记的平常叫声（成体和幼体各一个，照 `getAmbientSound`）、受伤声、死亡声（照 `getHurtSound`、`getDeathSound`，都是 `命名空间:事件名`）SHALL 在引擎原有的时机播放：随口叫、挨打没死、死亡。没登记的那一种不出声。

#### Scenario: 挨打出受伤声

- **WHEN** 测试类型登记受伤声 `rmc_test_e:critter.hurt`，一只成体被打了一下、没死
- **THEN** 它所在的位置放了一次 `rmc_test_e:critter.hurt`

#### Scenario: 死亡出死亡声

- **WHEN** 测试类型登记死亡声 `rmc_test_e:critter.death`，一只成体被打死
- **THEN** 它所在的位置放了一次 `rmc_test_e:critter.death`，没有放受伤声

#### Scenario: 幼体的平常叫声

- **WHEN** 测试类型登记平常叫声成体 `rmc_test_e:critter.ambient`、幼体 `rmc_test_e:critter.baby`；玩家站在一只幼体 4 格外，过 4000 刻
- **THEN** `rmc_test_e:critter.baby` 至少放过一次，`rmc_test_e:critter.ambient` 一次也没放

#### Scenario: 没登记就不出声

- **WHEN** 测试类型没有登记任何声音，一只成体被打了一下、没死
- **THEN** 没有放任何声音

### Requirement: 模组动物走引擎自带的行为

实体类 SHALL 能登记一份 `Wild`：引擎自带的动物行为（狼、狐狸、猫用的那套）要的数值，包括怕人、打猎、什么时候主动打人、成群还手、扑、刨土、爬树、立起来吼、认主人、不用鞍就能骑、马那样喂。登记了的类型按这份数值走，不跑登记的 Goal；掉落能按这一只挑表。猎物里没有注册的类型 SHALL 跳过。

#### Scenario: 主动打人的

- **WHEN** 测试模组登记一种 `Wild`，写明离它 12 格以内就打；夜里生存模式的玩家站在 2 格外，过 200 刻
- **THEN** 玩家被打过；难度是和平时没有被打

#### Scenario: 挨了打才还手的

- **WHEN** 测试模组登记一种不主动打人、会还手的 `Wild`，玩家打它一下
- **THEN** 打之前它的目标是空的，打之后追着打那个玩家

### Requirement: 引擎自带的生物

生物种类 SHALL 是运行时的编号：引擎原有 8 种占编号 0～7，都是原版的，`Kind::Cow` 到 `Kind::Bee`。没有模组注册实体类型时，这 8 种的存档名、尺寸、生命、速度、行为、掉落、自然生成的名单和生物计数 SHALL 不受模组接口影响。

#### Scenario: 原有各种的编号和数值

- **WHEN** 模组列表只有 `incontrol`
- **THEN** 生物种类一共 8 种；编号 0 是牛（存档名 `cow`，宽 0.9 高 1.4，生命 10，速度 0.2），编号 3 是鸡（`chicken`，0.4×0.7，生命 4，速度 0.25），编号 7 是蜜蜂（`bee`）；按编号排的存档名依次是 `cow`、`pig`、`sheep`、`chicken`、`wolf`、`fox`、`cat`、`bee`

#### Scenario: 按短名查原有的种类

- **WHEN** 按名字 `sheep` 查生物种类
- **THEN** 查到的是羊（编号 2）；按 `minecraft:sheep`、`Sheep` 查不到

#### Scenario: 自然生成的名单不变

- **WHEN** 模组列表只有 `incontrol`，取寒冷气候带（温度小于 0.15）的自然生成名单
- **THEN** 名单是狐狸 4、羊 3，顺序和权重都是这样

#### Scenario: 生物计数的长度

- **WHEN** 模组列表只有 `incontrol`，世界里放 2 头牛、1 只鸡，数一遍生物
- **THEN** 计数表有 8 项，牛那一项是 2，鸡那一项是 1，总数是 3
