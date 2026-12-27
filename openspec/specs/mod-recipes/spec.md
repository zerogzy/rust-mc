# mod-recipes Specification

## Purpose

模组登记自己的配方类型和序列化器，从模组 jar 的 `data/<命名空间>/recipe/` 读配方，按类型查；jar 里切石机、熔炉一族、营火的配方接到引擎的机器上。照 26.3 的 `RecipeType`、`RecipeSerializer`、`RecipeManager`。

## Requirements

### Requirement: 注册配方类型和序列化器

模组 SHALL 能在 `init` 里注册配方类型和序列化器，id 是 `<模组 id>:<路径>`。jar 里 `type` 等于序列化器 id 的配方 SHALL 交给它解析，解析出来的配方归它对应的类型。同一个 id 的类型或序列化器注册两次 SHALL 报错并停止启动，报错含这个 id。

#### Scenario: 自定义类型的配方能查到

- **WHEN** 测试模组注册类型和序列化器 `crushing`，jar 里 `data/rmc_test_a/recipe/crush_stone.json` 的 `type` 是 `rmc_test_a:crushing`，材料是石头，产出 2 个圆石
- **THEN** 按类型查到 1 条，id 是 `rmc_test_a:crush_stone`；拿石头去查得到这一条，产出 2 个圆石；拿泥土去查没有

#### Scenario: 两条都对得上时取第一条

- **WHEN** jar 里 `a_first.json` 和 `b_second.json` 的材料都是石头，产出分别是圆石和泥土
- **THEN** 拿石头去查得到 `rmc_test_a:a_first`；列出这个类型的全部配方，先后是 `a_first`、`b_second`

#### Scenario: 序列化器重名

- **WHEN** 测试模组两次注册序列化器 `crushing`
- **THEN** 启动失败，报错里含有 `rmc_test_a:crushing`

#### Scenario: 解析出错的配方

- **WHEN** jar 里一条 `rmc_test_a:crushing` 配方缺材料，序列化器返回错误；另一条写法正确
- **THEN** 正确的那条能查到；日志里有一条警告，同时含有出错的配方的 id 和序列化器给的错误

#### Scenario: 没有登记的类型

- **WHEN** jar 里一条配方的 `type` 是 `rmc_test_a:unknown`，没有模组登记它
- **THEN** 这条不加载，日志里有一条同时含有配方 id 和 `rmc_test_a:unknown` 的警告

### Requirement: 材料和产出的解析

序列化器 SHALL 能用框架给的方法解析材料（照 `Ingredient`：物品 id、`#标签`、id 的列表）和产出（照 `ItemStackTemplate`：`id`、`count`，`count` 缺省 1、范围 1～99）。

#### Scenario: 标签和列表

- **WHEN** 两条 `crushing` 配方的材料分别是 `#minecraft:planks` 和 `["minecraft:dirt", "minecraft:stone"]`
- **THEN** 橡木木板对得上第一条，泥土和石头都对得上第二条

#### Scenario: 产出的数量越界

- **WHEN** 一条 `crushing` 配方的产出 `count` 是 100
- **THEN** 这条不加载，日志里有一条含有配方 id 的警告

### Requirement: 切石机配方

jar 里 `minecraft:stonecutting` 的配方 SHALL 加进切石机，照 `StonecutterRecipe`：`ingredient`、`result`。同一种材料已有的配方排在前面。

#### Scenario: 切石机里能选

- **WHEN** jar 里一条切石配方材料是石头，产出 2 个 `rmc_test_a:widget`
- **THEN** 石头的切石产出比没有这个 jar 时多 1 项，排在最后，是 2 个 `rmc_test_a:widget`

#### Scenario: 切石机界面

- **WHEN** 装着上面的 jar，切石机界面里放 1 个石头，选最后一项，取走产出
- **THEN** 拿到 2 个 `rmc_test_a:widget`，石头用掉 1 个

#### Scenario: Macaw 的 960 条

- **WHEN** 读桥、栅栏、小径、屋顶、楼梯 5 个试点 jar，它们的方块物品都登记了
- **THEN** `minecraft:stonecutting` 的配方文件分别是 68、56、304、388、144 个；材料和产出都有的每一条都能在切石机里查到，没有关于切石配方的警告；其余的都是因为用到注册表里没有的原版物品

### Requirement: 炉子和营火的配方

jar 里 `minecraft:smelting`、`minecraft:campfire_cooking` 的配方 SHALL 分别只在熔炉、营火里能用，时间是配方的 `cookingtime`（刻）。缺 `cookingtime` 的不加载，写警告。原有的配方优先。引擎里没有机器的原版类型（高炉的 `minecraft:blasting`、烟熏炉的 `minecraft:smoking`、锻造台的等等）SHALL 跳过，写一条含有配方 id 和类型的警告。

#### Scenario: 熔炉烧模组的配方

- **WHEN** jar 里一条 `minecraft:smelting` 材料是 `rmc_test_a:widget`，产出 2 个金锭，`cookingtime` 是 40；熔炉里放 1 个 widget 和 1 个煤
- **THEN** 第 39 刻产出格是空的，第 41 刻时产出格里有 2 个金锭，原料格空了

#### Scenario: 放不下整份就不烧

- **WHEN** 同一条配方，产出格里已经有 63 个金锭
- **THEN** 过 100 刻，产出格还是 63 个，widget 还在

#### Scenario: 没有高炉和烟熏炉

- **WHEN** jar 里一种材料只有 `minecraft:blasting` 配方，另一种只有 `minecraft:smoking` 配方
- **THEN** 熔炉和营火都不能烧这两种材料；日志里各有一条同时含有配方 id 和类型的警告

#### Scenario: 营火

- **WHEN** jar 里一条 `minecraft:campfire_cooking` 材料是 `rmc_test_a:widget`，产出 2 个金锭，`cookingtime` 是 30；点着的营火上放 1 个 widget
- **THEN** 30 刻后掉出 2 个金锭，营火上空了

#### Scenario: 配方书和配方查看界面

- **WHEN** 装着一条 `minecraft:smelting`、一条 `minecraft:campfire_cooking` 配方的 jar，打开熔炉的配方书和配方查看界面
- **THEN** 烧炼的那条在熔炉的配方书里出现一次，在配方查看界面的烧炼类里出现一次；营火的那条不在熔炉的配方书里，在配方查看界面的营火类里出现一次；产出的数量和配方一致

#### Scenario: 缺时间

- **WHEN** jar 里一条 `minecraft:smelting` 没有 `cookingtime`
- **THEN** 不加载，日志里有一条含有配方 id 和 `cookingtime` 的警告

#### Scenario: 没有机器的类型

- **WHEN** jar 里一条配方的类型是 `minecraft:smithing_transform`
- **THEN** 不加载，日志里有一条同时含有配方 id 和 `minecraft:smithing_transform` 的警告

### Requirement: 产物接着用原料的内容

模组物品 SHALL 能在合成出来时按合成格里的东西改产物（内容、颜色、名字跟着走），也 SHALL 能认配方表里没有的摆法、自己给出产物。没这么做的物品 MUST NOT 受影响。

#### Scenario: 升一档内容还在

- **WHEN** 用起过名、染过颜色的皮革背包合成铜背包
- **THEN** 铜背包有同样的名字和颜色，是同一份内容

#### Scenario: 配方表里没有的摆法

- **WHEN** 背包左边放红色染料、右边放蓝色染料
- **THEN** 产物是主色红、边色蓝的背包

### Requirement: 换成另一种物品的配方

数据包和模组 SHALL 能写 `minecraft:crafting_transmute` 配方：一件 `input` 加一件 `material`，合成出 `result`，`input` 附带的数据 SHALL 跟着走。`material_count` 不是 1 或产出不是 1 个的写法还不支持，SHALL 跳过这条并写一条含有配方 id 的警告。

#### Scenario: 附带的数据跟着走

- **WHEN** 模组配方把附带数据是 7 的铁斧加一把斧子换成钻石斧
- **THEN** 合成出一把附带数据是 7 的钻石斧

#### Scenario: 要两件材料

- **WHEN** 配方写了 `material_count` 是 2
- **THEN** 这条不加载，日志里有一条含有配方 id 的警告
