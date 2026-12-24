# compat-bridge-items Specification

## Purpose

走兼容桥的 NeoForge 26.3 模组 jar 的物品：食物和 `Consumable` 属性照搬，`Item` 子类重写的吃完、使用、右键方块和生物、提示文字回调到它的 Java 代码；用 Spooky Foods 的原 jar 和移植版逐项对照。

## Requirements

### Requirement: 食物属性

`Item.Properties` 的 `food`、`usingConvertsTo` 和 `Consumable` SHALL 对到引擎的物品属性：营养、饱和、随时能吃、吃多少刻、吃完换成的物品、是不是喝的。`Consumable` 带的吃完效果（加效果、按概率加、去掉某个、去掉全部）SHALL 在吃完时生效。

#### Scenario: 食物的数值

- **WHEN** 测试模组注册食物 `snack`（营养 4、饱和系数 0.3、随时能吃、吃 0.8 秒、换成碗、最多叠 16 个）
- **THEN** 引擎里它的营养是 4，吃完加的饱和是 2.4，随时能吃，吃 16 刻，换成 `minecraft:bowl`，最多叠 16 个

#### Scenario: 默认的吃法

- **WHEN** 食物只给了 `FoodProperties`
- **THEN** 吃 32 刻，不能随时吃，不换成别的物品

#### Scenario: 喝的

- **WHEN** 物品用 `Consumables.defaultDrink()`、没有 `FoodProperties`
- **THEN** 饱着也能喝，引擎认为它是喝的，喝完饥饿值不变、数量少 1

#### Scenario: 吃完的效果

- **WHEN** 物品没有重写任何方法，`Consumable` 带"加速度 200 刻等级 1"和"去掉中毒"，中毒的玩家吃完它
- **THEN** 玩家身上有速度 200 刻等级 1，没有中毒

### Requirement: 物品的方法回调到 Java

`Item` 子类重写的 `finishUsingItem`、`use`、`useOn`、`interactLivingEntity`、`appendHoverText` SHALL 由引擎在对应的时候调，返回值照 26.3 的规则起作用；里面调 `super` SHALL 得到引擎的默认行为。一样都没重写的物品 SHALL 不进 JVM。

#### Scenario: 吃完调 super 再做事

- **WHEN** 测试模组的食物重写 `finishUsingItem`，先调 `super`，再给玩家加发光 100 刻，生存模式的玩家吃掉 3 个里的一个
- **THEN** 饥饿值和饱和加了，手里剩 2 个，身上有发光 100 刻

#### Scenario: 吃完换掉返回的物品

- **WHEN** 食物的 `finishUsingItem` 不调 `super`，返回一个钻石
- **THEN** 饥饿值不变，手里是一个钻石

#### Scenario: 对空使用

- **WHEN** 物品重写 `use`，消耗 1 个并返回 `SUCCESS.heldItemTransformedTo(金锭)`，生存模式对空使用
- **THEN** 结果是成功，手里是金锭

#### Scenario: use 里调 super

- **WHEN** 食物重写 `use`，潜行时返回 `FAIL`，否则返回 `super.use`
- **THEN** 饿着、不潜行时开始吃；潜行时不吃，结果是失败

#### Scenario: 右键方块

- **WHEN** 物品重写 `useOn`，把点到的石头换成圆石、磨损 1 点并返回 `SUCCESS`，右键一块石头
- **THEN** 那一格是圆石，物品磨损 1，结果是成功；创造模式不磨损

#### Scenario: 右键生物

- **WHEN** 物品重写 `interactLivingEntity`，给目标加发光并返回 `SUCCESS`，右键一只牛
- **THEN** 结果是成功，这只牛身上有发光

#### Scenario: 提示文字

- **WHEN** 物品重写 `appendHoverText`，加一行带参数的灰色翻译文字和一行写死的文字
- **THEN** 提示框多出这两行，翻译键、参数、颜色和文字对得上

#### Scenario: 没重写的不进 JVM

- **WHEN** 吃完一个没重写任何方法、`Consumable` 不带效果的食物
- **THEN** 前后 `jvmbridge::upcalls()` 不变，饥饿值照常加

### Requirement: 物品的方法出错

物品的方法抛异常 SHALL 不让游戏退出：写一条含物品 id、方法名和异常类名的错误，同一个物品的同一个方法只写一次，这次按没有重写处理。吃完时 SHALL 不重复结算。

#### Scenario: 调过 super 以后抛异常

- **WHEN** 食物的 `finishUsingItem` 先调 `super` 再抛 `IllegalStateException`，玩家吃掉 5 个里的 2 个
- **THEN** 每次饥饿值只加一份、数量少 1，日志里只有一条含物品 id、`finishUsingItem`、`IllegalStateException` 的错误

#### Scenario: 没调 super 就抛异常

- **WHEN** 食物的 `finishUsingItem` 一开始就抛异常
- **THEN** 饥饿值照加一份，数量少 1

### Requirement: Java 交出的命令

Java 里对玩家、生物和世界的操作 SHALL 照 design.md D8 的表变成引擎的命令，按调用的先后执行。引擎里没有的效果或生物 SHALL 写一条警告、不做。

#### Scenario: 对玩家的命令

- **WHEN** 物品吃完时依次加力量、去掉中毒、设冻结 100 刻、扣 2 点血、说一句话、给一个钻石
- **THEN** 引擎依次收到这六条命令，数值对得上

#### Scenario: 点燃会清掉冻结

- **WHEN** 冻结着的玩家吃完一个点燃 3 秒的食物
- **THEN** 玩家着火 60 刻，冻结是 0

#### Scenario: 对世界的命令

- **WHEN** 物品吃完时在玩家的位置放一个 `sonic_boom` 粒子、炸一次（威力 2、`TNT`）、生成一只鸡
- **THEN** 引擎收到粒子、爆炸、生成生物三条命令，位置、威力、种类对得上

#### Scenario: 引擎没有的效果

- **WHEN** 给玩家加一个引擎没有的原版效果
- **THEN** 没有命令，日志里有一条含这个效果 id 的警告

### Requirement: Spooky Foods 原 jar 和移植版一致

`ls_spooky_foods-1.0.3-neoforge-26.3.jar` 走兼容桥 SHALL 和手工移植版 `mods/ls_spooky_foods` 逐项一致：物品和分页、食物属性、吃完的效果。`Math.random()` 决定的分支按出现过的结果和频率比（design.md D10）。启动参数 `--mods` 里没有 `ls_spooky_foods` 时 SHALL 由桥装它的 jar。

#### Scenario: 注册的内容一致

- **WHEN** 两种装法各走完启动
- **THEN** 物品 id 和先后、最多叠几个、营养、饱和、随时能吃、吃多少刻、换成什么、分页的标题、图标和内容都一致，走桥的那边日志里没有错误

#### Scenario: 吃完的效果一致

- **WHEN** 两种装法各让生存模式的玩家把 14 种食物各吃完很多次
- **THEN** 每种食物出现过的结果（饥饿值、饱和、手里剩的、效果、着火、冻结、爆炸、粒子、生成的生物）一致，每种结果的频率相差不超过 0.03

#### Scenario: 岩浆曲奇延后加效果

- **WHEN** 两种装法各吃完一个岩浆曲奇，再走 100 刻
- **THEN** 都在第 80 刻前后（相差不超过 1 刻）加上抗火 540 刻等级 1

#### Scenario: 不缺类和成员

- **WHEN** 对这个 jar 跑链接检查工具
- **THEN** 退出码 0

#### Scenario: 试玩

- **WHEN** 客户端用不含 `ls_spooky_foods` 的 `--mods` 启动，跑 `--ui-test bridge-play:eat`，玩家按住使用键吃掉灰烬苹果和岩浆曲奇
- **THEN** 退出码 0，饥饿值涨了，身上有抗火，手里的贴图正常
