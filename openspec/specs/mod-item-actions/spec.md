# mod-item-actions Specification

## Purpose

模组物品除了吃以外的行为：右键方块、对空使用、右键生物、耐久和损坏、吃完的完整语义、当燃料、提示文字；以及模组方块的旋转镜像和处理器里查放置状态。命名和语义照原版 26.3 的 `net.minecraft.world.item.Item`、`ItemStack`。试点是 Macaw's Windows 和 Macaw's Furniture 的物品。食物数值本身在 `item-behavior` 能力里。

## Requirements

### Requirement: 物品右键方块

模组物品的行为 SHALL 能定义 `use_on`（照 26.3 `Item.useOn`）。玩家拿着它右键方块时，方块自己没有反应（或潜行跳过了方块的反应）以后调用一次，行为拿得到点到的格子、面和点，能读写世界。返回 `Success` 或 `Consume` 时这次右键 SHALL 到此为止，`Success` 挥手，`Consume` 不挥手；返回 `Fail` 时 SHALL NOT 再走对空使用和另一只手；返回 `Pass` 时 SHALL 接着走对空使用。带行为的方块物品，`use_on` 返回 `Pass` 时 SHALL 照常放方块。方块物品用 `Registrar::block_item_with` 带行为。

#### Scenario: 改世界并挥手

- **WHEN** 生存玩家拿着 `rmc_test_a:wand`（耐久 3，`use_on` 在点到的面外面那格放 `minecraft:gold_block`、掉 1 点耐久、返回 `Success`）右键石头顶面
- **THEN** 石头上面那格是 `minecraft:gold_block`，`wand` 的损坏值是 1，这次右键有一次挥手

#### Scenario: 方块的反应在前

- **WHEN** 玩家不潜行，拿着 `rmc_test_a:wand` 右键 `rmc_test_a:toggle`
- **THEN** `toggle` 的 `on` 变成 `true`，没有放出 `minecraft:gold_block`，`wand` 的损坏值是 0

#### Scenario: Fail 不再往下走

- **WHEN** 玩家主手拿 `rmc_test_a:refuser`（`use_on` 返回 `Fail`，`use_item` 会记一次调用），副手拿 `minecraft:stone`，右键石头顶面
- **THEN** `refuser` 的 `use_item` 被调 0 次，石头上面那格还是空气

#### Scenario: Pass 接着对空使用

- **WHEN** 生存玩家拿着 3 个 `rmc_test_a:passer`（`use_on` 返回 `Pass`，`use_item` 消耗 1 个、返回 `Success`）右键石头顶面
- **THEN** `use_on` 和 `use_item` 各被调一次，手里剩 2 个

#### Scenario: 方块物品返回 Pass 照常放

- **WHEN** 玩家拿着 `rmc_test_a:turner`（方块物品，`use_on` 潜行时返回 `Success`，否则返回 `Pass`）不潜行右键石头顶面
- **THEN** 石头上面那格是 `rmc_test_a:turner`

#### Scenario: 方块物品自己处理了就不放

- **WHEN** 玩家潜行拿着 `rmc_test_a:turner` 右键石头顶面
- **THEN** 石头上面那格还是空气，手里数量不变

#### Scenario: 创造模式数量还原

- **WHEN** 创造模式的玩家拿着 3 个 `rmc_test_a:stamp`（`use_on` 用 `shrink` 减 1 个、返回 `Success`）右键石头顶面
- **THEN** 手里还是 3 个；换成生存模式做同样的事，手里剩 2 个

### Requirement: 物品对空使用

模组物品的行为 SHALL 能定义 `use_item`（照 26.3 `Item.use`）。没指着方块、或者右键方块没有结果时，对拿着它的那只手调用一次。返回 `Success`、`Consume` 时这次右键 SHALL 到此为止；返回 `Pass`、`Fail` 时 SHALL 轮到另一只手。行为能把手上的物品换成别的（照 `heldItemTransformedTo`），只在返回 `Success`、`Consume` 时生效。没有定义 `use_item` 的食物 SHALL 照旧能吃；定义了又没有调默认实现的 SHALL NOT 开始吃。

#### Scenario: 换掉手上的物品

- **WHEN** 生存玩家拿着 1 个 `rmc_test_a:swapper`（`use_item` 换成 1 个 `minecraft:stick`、返回 `Success`）对着天空右键
- **THEN** 手里是 1 个 `minecraft:stick`

#### Scenario: Consume 不挥手

- **WHEN** 玩家拿着 `rmc_test_a:quiet`（`use_item` 返回 `Consume`）对着天空右键
- **THEN** `use_item` 被调一次，没有挥手

#### Scenario: Pass 轮到副手

- **WHEN** 玩家主手拿 `rmc_test_a:shrugger`（`use_item` 记一次调用、返回 `Pass`），副手拿 `rmc_test_a:swapper`，对着天空右键
- **THEN** `shrugger` 的 `use_item` 被调一次，副手变成 `minecraft:stick`

#### Scenario: 只带吃完行为的食物照旧能吃

- **WHEN** 饥饿值 10 的生存玩家拿着 `rmc_test_a:tonic` 按住使用键 40 刻
- **THEN** 手里少 1 个，饥饿值是 12

#### Scenario: 重写了对空使用的食物不开始吃

- **WHEN** 饥饿值 10 的生存玩家拿着 `rmc_test_a:decoy`（食物，`use_item` 返回 `Success`，没有调默认实现）按住使用键 40 刻
- **THEN** 手里数量不变，饥饿值还是 10

### Requirement: 物品右键生物

模组物品的行为 SHALL 能定义 `interact_living_entity`（照 26.3 `Item.interactLivingEntity`）。玩家拿着它右键一只生物，生物自己没有反应时调用，行为拿得到这只生物并能改它。返回 `Success`、`Consume` 时这次右键 SHALL 到此为止；否则接着轮到另一只手，两只手都没有结果时照没点到生物往下走。右键实体事件被取消时 SHALL NOT 调用。创造模式的玩家手上的物品 SHALL NOT 变。

#### Scenario: 对生物使用

- **WHEN** 生存玩家拿着 3 个 `rmc_test_a:tamer`（`interact_living_entity` 记下生物的种类、消耗 1 个、返回 `Success`）右键一头成年的牛
- **THEN** 记下的是牛，恰好一次，手里剩 2 个，有一次挥手

#### Scenario: 生物的反应在前

- **WHEN** 玩家拿着 `rmc_test_a:tamer` 右键一只上了鞍的成年猪（自己的反应是让玩家骑上去）
- **THEN** 玩家骑上猪，`interact_living_entity` 被调 0 次

#### Scenario: 事件取消了不调

- **WHEN** 有处理器取消右键实体事件，玩家拿着 `rmc_test_a:tamer` 右键一头牛
- **THEN** `interact_living_entity` 被调 0 次，手里数量不变

#### Scenario: 创造模式不消耗

- **WHEN** 创造模式的玩家拿着 3 个 `rmc_test_a:tamer` 右键一头牛
- **THEN** `interact_living_entity` 被调一次，手里还是 3 个

### Requirement: 耐久和损坏

行为 SHALL 能让手上的物品掉耐久（照 26.3 `ItemStack.hurtAndBreak`）：损坏值加上给的数，到达耐久上限时物品坏掉，这一叠少 1 个，并在玩家位置放 `entity.item.break` 的声音。没有耐久的物品和创造模式的玩家 SHALL NOT 受影响。`hurt_without_breaking`（照同名方法）最多损坏到上限减 1。

#### Scenario: 用到坏掉

- **WHEN** 生存玩家拿着新的 `rmc_test_a:wand`（耐久 3）对三块不同的石头各右键一次
- **THEN** 前两次以后损坏值分别是 1、2，第三次以后手里是空的，第三次有一次 `entity.item.break` 的声音，前两次没有

#### Scenario: 创造模式不掉耐久

- **WHEN** 创造模式的玩家拿着 `rmc_test_a:wand` 右键石头 5 次
- **THEN** `wand` 还在，损坏值是 0

#### Scenario: 没有耐久的物品

- **WHEN** 对没有耐久的 `rmc_test_a:pebble` 调 `hurt_and_break(5)`
- **THEN** 返回 false，这一叠不变

#### Scenario: 不会弄坏的掉法

- **WHEN** 对新的 `rmc_test_a:wand`（耐久 3）调 `hurt_without_breaking(100)`
- **THEN** 损坏值是 2，物品还在

### Requirement: 吃完的完整语义

行为 SHALL 能定义 `finish_using`（照 26.3 `Item.finishUsingItem`）：自己决定做不做默认结算（加饥饿值和饱和、减 1 个），在它前后做事，并返回吃完以后手上的物品。返回的数量比吃之前少、而且物品写了吃完换成什么时，SHALL 对返回的物品做替换（照 `ItemStack.finishUsingItem`）。没定义 `finish_using` 的物品结果 SHALL 和原来一样；`finish_using_item` 仍在最后调用一次。

#### Scenario: 换掉返回的物品

- **WHEN** 饥饿值 10 的生存玩家吃完 3 个一叠的 `rmc_test_a:gilded`（营养 4；`finish_using` 做默认结算，返回 1 个 `minecraft:gold_ingot`）里的一个
- **THEN** 手里是 1 个 `minecraft:gold_ingot`，饥饿值是 14

#### Scenario: 跳过默认结算

- **WHEN** 饥饿值 10 的生存玩家吃完 `rmc_test_a:mirage`（营养 4；`finish_using` 不做默认结算，原样返回）
- **THEN** 手里数量不变，饥饿值还是 10

#### Scenario: 在默认结算之前做事

- **WHEN** 饥饿值 10 的生存玩家吃完 `rmc_test_a:taster`（营养 4；`finish_using` 先记下饥饿值，再做默认结算，再记一次）
- **THEN** 记下的是 10 和 14

#### Scenario: 返回空的时候换成容器

- **WHEN** 生存玩家吃完 3 个一叠的 `rmc_test_a:gulp`（吃完换成 `minecraft:bowl`；`finish_using` 做默认结算，返回空）里的一个
- **THEN** 手里是 1 个 `minecraft:bowl`

### Requirement: 模组物品当燃料

模组注册物品时 SHALL 能写燃烧刻数（照 26.3 `Item.Properties.cookingFuel`）。写了的物品 SHALL 能放进熔炉的燃料格并烧这么多刻；没写的 SHALL NOT 能当燃料。原版燃料的刻数 SHALL 不变。

#### Scenario: 写了燃烧刻数

- **WHEN** 测试模组注册了 `rmc_test_a:coal_chip`（燃烧 300 刻）
- **THEN** 规则表里 `coal_chip` 的燃烧时间是 300，它在燃料列表里

#### Scenario: 熔炉里烧 300 刻

- **WHEN** 熔炉里放 64 个 `minecraft:cobblestone` 和 1 个 `rmc_test_a:coal_chip`，走 400 刻
- **THEN** 炉子点着过，走完时已经熄了，产出 1 个 `minecraft:stone`

#### Scenario: 没写的不能烧

- **WHEN** 查 `rmc_test_a:pebble` 和 `minecraft:coal` 的燃烧时间
- **THEN** `pebble` 是 0，`coal` 是 1600

### Requirement: 物品的提示文字

行为 SHALL 能给提示框加几行文字（照 26.3 `Item.appendHoverText`）：翻译键（可以带参数）或者现成的文字，每行有颜色。这些行 SHALL 按加的顺序排在物品名字下面、耐久上面。

#### Scenario: 排在名字和耐久之间

- **WHEN** 看一个损坏值 1 的 `rmc_test_a:labeled`（耐久 10，`append_hover_text` 加一行灰色的翻译键 `rmc_test_a.labeled.desc` 和一行金色的文字"第二行"）的提示框
- **THEN** 从上到下是：物品名字、`rmc_test_a.labeled.desc` 的译文（灰色 `0xFFAAAAAA`）、"第二行"（`0xFFFFAA00`）、耐久

#### Scenario: 没有提示文字的物品

- **WHEN** 看 `rmc_test_a:pebble` 的提示框
- **THEN** 只有物品名字一行

### Requirement: 模组方块的旋转和镜像

方块行为 SHALL 能定义 `rotate`、`mirror`（照 26.3 `BlockBehaviour` 的同名方法），默认返回原状态。轻松建造的旋转、镜像，和沉浸工程的锤子、转台、多方块，转模组方块时 SHALL 用行为的结果；原版和老模块的方块 SHALL 和原来一样。

#### Scenario: 用行为的结果

- **WHEN** 把 `rmc_test_a:turner`（`rotate` 转 `facing`，`mirror` 照 `HorizontalDirectionalBlock`）的 `facing=north` 状态顺时针转一下，再把 `facing=north` 南北镜像、东西镜像各一次
- **THEN** 分别是 `east`、`south`、`north`

#### Scenario: 没定义的不变

- **WHEN** 把 `rmc_test_a:facing`（有 `facing` 属性，没定义 `rotate`、`mirror`）的 `facing=north` 状态顺时针转一下、南北镜像一次
- **THEN** 两次都还是 `facing=north`

#### Scenario: 原版方块不变

- **WHEN** 把 `minecraft:oak_stairs` 的 `facing=north` 状态顺时针转一下
- **THEN** 是 `facing=east`

#### Scenario: 轻松建造镜像时用行为

- **WHEN** 轻松建造的剪贴快照里有一格 `rmc_test_a:facing` 的 `facing=east` 和一格 `rmc_test_a:turner` 的 `facing=east`，把快照东西镜像
- **THEN** 前者还是 `facing=east`，后者变成 `facing=west`

### Requirement: 处理器里查放置状态

事件处理器的上下文 SHALL 能查一个物品点在某处会放到哪一格、放成什么状态（照 26.3 `BlockItem` 用的 `getStateForPlacement`、`canSurvive`、`canBeReplaced` 和碰撞检查），放不了时没有结果；也能查一个方块状态在某一格站不站得住。查询 SHALL NOT 改变世界。右键方块事件 SHALL 带上点到的点。

#### Scenario: 查到的和真放的一样

- **WHEN** 处理器在右键方块事件里查 `minecraft:oak_stairs` 点在石头侧面上半截会放成什么，事件放行后玩家真的放下去
- **THEN** 查到的格子和状态同真放下去的一样，`half` 是 `top`

#### Scenario: 模组方块问它的行为

- **WHEN** 处理器查 `rmc_test_a:picky`（`get_state_for_placement` 返回 None）
- **THEN** 没有结果

#### Scenario: 站不住和不是方块的

- **WHEN** 处理器查 `minecraft:torch` 点在一格四周和下面都是空气的方块位置能不能站住，以及查 `minecraft:stick` 会放成什么
- **THEN** 火把站不住，木棍没有结果

#### Scenario: 撞着玩家放不了

- **WHEN** 处理器查 `minecraft:stone` 点在玩家脚下那格的顶面会放成什么
- **THEN** 没有结果

#### Scenario: 查询不改世界

- **WHEN** 处理器查了 `minecraft:oak_stairs` 的放置状态，然后取消这次右键
- **THEN** 世界里没有任何一格改变，也没有声音和掉落物

### Requirement: 窗户和家具试点照 jar

`mcwwindows` 的 `hammer`、`key` 和三种材料 SHALL 照 jar（2.4.3）的 `Hammer`、`Key`、`ToolTip` 类各有一行灰色提示文字。窗户和柜台（家具 3.4.2）的 `rotate`、`mirror` SHALL 照各自的类：没有重写的返回原状态。`FuelItemBlock` 和家具 `ItemBlock` 的 `getBurnTime` 在 26.3 里没有调用者，所以这些物品 SHALL NOT 能当燃料。

#### Scenario: 锤子和钥匙的提示

- **WHEN** 用英文看 `mcwwindows:hammer` 和 `mcwwindows:key` 的提示框
- **THEN** 名字下面各有一行灰色文字，分别是 "Right click on a window, to change their shape" 和 "Right click on a window, to lock them."

#### Scenario: 材料的提示

- **WHEN** 看 `mcwwindows:window_base`、`window_half_bar_base`、`window_centre_bar_base` 的提示框
- **THEN** 名字下面各有一行灰色的 `mcwwindows.crafting.desc` 的译文

#### Scenario: 普通窗户没有提示

- **WHEN** 看 `mcwwindows:oak_window2` 的提示框
- **THEN** 只有物品名字一行

#### Scenario: 窗户转和翻

- **WHEN** 把 `mcwwindows:oak_window2` 的 `facing=north` 状态顺时针转一下、南北镜像一次
- **THEN** 分别是 `facing=east`、`facing=south`

#### Scenario: 没写镜像的窗户类

- **WHEN** 把每个用 `Curtain`、`Shutter`、`Parapet`、`Blinds`、`ArrowSill`、`GothicWindow`、`OneWayGlass`、`OneWayPane` 类的窗户方块的 `facing=north` 状态顺时针转一下、南北镜像一次
- **THEN** 转的是 `facing=east`，镜像的还是 `facing=north`

#### Scenario: 柜台转和翻

- **WHEN** 把 `mcwfurnitures:oak_cupboard_counter` 的 `facing=north,hinge=left` 状态顺时针转一下、南北镜像一次
- **THEN** 转的是 `facing=east,hinge=left`，镜像的和原来一样

#### Scenario: 不当燃料

- **WHEN** 查 `mcwwindows` 全部物品和 `mcwfurnitures` 全部物品的燃烧时间
- **THEN** 都是 0

### Requirement: 用的时候不出声、每刻做点事

物品 SHALL 能登记成用的时候手不动、没有吃的声音和碎屑（照 26.3 `Consumable` 的 `ItemUseAnimation.NONE`、不带声音、`hasConsumeParticles(false)`）。行为 SHALL 能定义 `on_use_tick`（照 26.3 `Item.onUseTick`）：按着用的时候每刻调一次，松手或用完就不再调。

#### Scenario: 搓肥皂

- **WHEN** 按着屠宰工艺的肥皂搓到用完
- **THEN** 每刻冒泡，一直没有吃东西的声音和碎屑

### Requirement: 按住用到松手

`ItemUse::start_using` SHALL 让玩家开始按住用手上的物品（照 26.3 `Player.startUsingItem`），最多用给的刻数（`getUseDuration`）。按住时每刻调 `on_use_tick`；松手时 SHALL 调一次 `release_using`（照 26.3 `Item.releaseUsing`），参数里有还剩几刻，行为能改手上这一叠、交出命令。换了手上的东西 SHALL 停下来而且不调。

#### Scenario: 松手

- **WHEN** 按住 12 刻再松手
- **THEN** `release_using` 调了一次，算出来用了 12 刻，改过的物品在手上

#### Scenario: 中途换东西

- **WHEN** 按住时换到别的快捷栏格
- **THEN** 停下来了，`release_using` 没有调

### Requirement: 扔出去的物品

`Level::throw_item` SHALL 让一叠物品照 26.3 `ThrowableItemProjectile` 飞：每刻先看这一步撞没撞上，再走、乘 0.99、按物品给的重力往下掉；世界边界也算撞上，刚出手 5 刻以内不砸扔的人。撞上时 SHALL 调物品行为的 `on_projectile_hit`（照 `Projectile.onHit`）并消失；没有行为的物品只是消失。联机的玩家 SHALL 看得到它飞。

#### Scenario: 砸到方块

- **WHEN** 朝一面墙扔一件带行为的物品
- **THEN** 行为收到撞上的点和那一格，物品没了

#### Scenario: 不砸自己

- **WHEN** 玩家贴着自己扔出去
- **THEN** 前几刻从自己身上穿过去

### Requirement: 立着和贴墙的方块物品

模组 SHALL 能让一件物品对应两种方块（26.3 `StandingAndWallBlockItem`、`HangingSignItem`）：点墙面放贴墙的那种，别的地方放立着的或吊着的。

#### Scenario: 贴墙

- **WHEN** 拿模组的告示牌点方块的侧面，再点顶面
- **THEN** 分别放下贴墙的和立着的

### Requirement: 物品的攻击伤害和攻击速度

模组物品 SHALL 能带攻击伤害和攻击速度的加值（26.3 `ItemAttributeModifiers` 主手的两条），拿在主手里 SHALL 起作用。打中一下、挖掉一个方块各磨损几点 SHALL 照它登记的（26.3 `Weapon.itemDamagePerAttack`、`Tool.damagePerBlock`），没登记的 SHALL NOT 磨损。

#### Scenario: 拿刀打

- **WHEN** 拿着加 2.5 点攻击伤害、登记了打一下磨损 1 的物品打一头牛
- **THEN** 牛掉的血是空手的 1 点加上 2.5 点，物品磨损 1

### Requirement: 界面里两叠东西碰到一起

模组物品 SHALL 能接管界面里的右键（`Item.overrideStackedOnOther`、`overrideOtherStackedOnMe`）：它在鼠标上点格子时，和它在格子里被点时。它说办完了，SHALL NOT 再照平常拿放。

#### Scenario: 鼠标上的袋子点格子

- **WHEN** 鼠标上拿着便当袋，右键放着面包的格子，再右键空格子；换成袋子在格子里、鼠标拿着苹果右键它
- **THEN** 面包先进了袋子，再到了空格子里；苹果进了袋子

### Requirement: 合成后剩下的

模组物品 SHALL 能定合成一次以后每一格剩什么（`CustomRecipe.getRemainingItems`）；没定的 SHALL 照平常留空桶这些。

#### Scenario: 拌凉菜的油壶

- **WHEN** 三根折耳根和一壶 5 份的特级辣椒油合成凉拌折耳根，拿走
- **THEN** 油壶还在合成格里，剩 3 份油，折耳根用掉了
