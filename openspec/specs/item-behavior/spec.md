# item-behavior Specification

## Purpose

模组注册的物品怎样带上食物数值、吃完以后换成的物品和吃完时的行为。命名和语义照原版 26.3 的 `net.minecraft.world.item.Item`、`Item.Properties`、`FoodProperties`、`Consumable`、`UseRemainder`。本能力只管“吃”这一种用法；`Item.use`、`Item.useOn` 和耐久不在本能力里。

## Requirements

### Requirement: 注册物品时写食物数值

模组注册物品时 SHALL 能写食物数值：营养、饱和系数、是否不饿也能吃（照 `FoodProperties` 的 `nutrition`、`saturationModifier`、`canAlwaysEat`），以及吃多少秒（照 `Consumable.consumeSeconds`，不写是 1.6 秒，即 32 刻）。有食物数值的物品玩家 SHALL 能吃，计时和原版食物用同一套。吃完后饥饿值 = min(原值 + 营养, 20)，饱和 = min(原值 + 营养 × 饱和系数 × 2, 新的饥饿值)（照 `FoodData.eat`），手里数量减 1。饥饿值是 20 的生存玩家 SHALL NOT 能吃没标“不饿也能吃”的物品。没有食物数值的模组物品 SHALL NOT 能吃。

#### Scenario: 吃完加饥饿值和饱和

- **WHEN** 测试模组注册了 `rmc_test_a:snack`（营养 4、饱和系数 1.2），饥饿值 10、饱和 0 的生存玩家吃完一个
- **THEN** 玩家饥饿值是 14，饱和是 9.6，手里这一叠少 1 个

#### Scenario: 饱和不超过饥饿值

- **WHEN** 饥饿值 18、饱和 18 的生存玩家吃完一个 `rmc_test_a:feast`（营养 14、饱和系数 5.0）
- **THEN** 玩家饥饿值是 20，饱和是 20

#### Scenario: 不饿吃不了

- **WHEN** 饥饿值 20 的生存玩家拿着 `rmc_test_a:snack` 按住使用键 40 刻
- **THEN** 手里数量不变，饥饿值和饱和不变

#### Scenario: 标了不饿也能吃

- **WHEN** 饥饿值 20 的生存玩家拿着 `rmc_test_a:drink`（营养 3、饱和系数 0.8、不饿也能吃）按住使用键 40 刻
- **THEN** 手里这一叠少 1 个

#### Scenario: 不写秒数时和面包同一刻吃完

- **WHEN** 两个状态相同的世界里，饥饿值 10 的玩家在同一刻分别开始吃 `rmc_test_a:snack` 和 `minecraft:bread`
- **THEN** 两边在同一刻吃完（数量在同一刻减 1），这一刻之前两边数量都没变

#### Scenario: 写了 1.5 秒的比面包早 2 刻吃完

- **WHEN** 两个状态相同的世界里，饥饿值 10 的玩家在同一刻分别开始吃 `rmc_test_a:soup`（吃 1.5 秒）和 `minecraft:bread`
- **THEN** `rmc_test_a:soup` 比面包早 2 刻吃完

#### Scenario: 没有食物数值的吃不了

- **WHEN** 饥饿值 10 的生存玩家拿着没写食物数值的 `rmc_test_a:pebble` 按住使用键 40 刻
- **THEN** 手里数量不变，饥饿值和饱和不变

### Requirement: 吃完换成别的物品

模组注册物品时 SHALL 能写吃完换成什么物品（照 `Item.Properties.usingConvertsTo`、`UseRemainder.convertIntoRemainder`）。吃完时：手里这一叠原来只有 1 个的，这一格 SHALL 变成 1 个换成的物品；原来多于 1 个的，数量减 1，换成的物品 SHALL 放进玩家背包，背包放不下时掉在玩家所在位置。创造模式的玩家吃完，数量 SHALL NOT 减少，也 SHALL NOT 得到换成的物品。

#### Scenario: 只有一个时手里变成换成的物品

- **WHEN** 生存玩家吃完手里唯一一个 `rmc_test_a:soup`（吃完换成 `minecraft:bowl`）
- **THEN** 手里这一格是 1 个 `minecraft:bowl`

#### Scenario: 多个时换成的物品进背包

- **WHEN** 生存玩家手里有 3 个 `rmc_test_a:stew`（最多叠 16，吃完换成 `minecraft:bowl`），背包里有空格，吃完一个
- **THEN** 手里是 2 个 `rmc_test_a:stew`，背包里多了 1 个 `minecraft:bowl`

#### Scenario: 背包满了掉在脚下

- **WHEN** 生存玩家手里有 3 个 `rmc_test_a:stew`，背包其余格子全是叠满的圆石，吃完一个
- **THEN** 手里是 2 个 `rmc_test_a:stew`，世界里多了一个 1 个 `minecraft:bowl` 的掉落物，离玩家不超过 2 格

#### Scenario: 创造模式不减也不换

- **WHEN** 创造模式的玩家吃完手里唯一一个 `rmc_test_a:drink`（不饿也能吃，吃完换成 `minecraft:glass_bottle`）
- **THEN** 手里还是 1 个 `rmc_test_a:drink`，背包里没有多出 `minecraft:glass_bottle`

### Requirement: 吃完时调用物品行为

模组注册物品时 SHALL 能带一个行为。玩家吃完这个物品时，在食物数值加上、物品换好之后，行为的 `finish_using_item` SHALL 被调用恰好一次（照 `Item.finishUsingItem`）；没吃完（中途松开、中途换了手里的物品）SHALL NOT 调用。行为里拿得到玩家的状态、所在位置和一个随机数来源，可以交出命令（给玩家加药水效果、给物品、发消息等），这些命令和事件处理器交出的命令走同一条执行路径。随机数来源 SHALL 是确定的：同一个世界种子、同样的操作顺序，结果相同。

#### Scenario: 吃完调用一次

- **WHEN** 测试模组给 `rmc_test_a:tonic`（营养 2、饱和系数 0.5）带的行为在 `finish_using_item` 里给玩家加抗火 400 刻、amplifier 1，饥饿值 10 的生存玩家吃完一个
- **THEN** 行为被调用恰好 1 次，玩家身上有抗火，剩余 400 刻、amplifier 1

#### Scenario: 没吃完不调用

- **WHEN** 玩家开始吃 `rmc_test_a:tonic`，第 10 刻松开使用键
- **THEN** 行为被调用 0 次，玩家身上没有抗火，手里数量不变

#### Scenario: 调用时食物数值已经加上

- **WHEN** 饥饿值 10 的生存玩家吃完一个 `rmc_test_a:tonic`，行为把调用时读到的玩家饥饿值记下来
- **THEN** 记下来的饥饿值是 12

#### Scenario: 随机数是确定的

- **WHEN** 测试模组的 `rmc_test_a:gamble` 的行为按 30% 的概率给玩家加中毒，用同一个种子建两个世界，各让玩家吃 100 次，记下每一次有没有中毒
- **THEN** 两个世界记下来的 100 个结果逐个相同

### Requirement: 原版食物不受影响

装了带食物数值的模组以后，原版食物的数值、吃的时长和吃完的效果 SHALL 和没装时一样。

#### Scenario: 面包的数值不变

- **WHEN** 模组列表里有测试模组，饥饿值 10、饱和 0 的生存玩家吃完一个 `minecraft:bread`
- **THEN** 玩家饥饿值是 15，饱和是 6（照原版 `Foods.BREAD`：营养 5、饱和系数 0.6）
