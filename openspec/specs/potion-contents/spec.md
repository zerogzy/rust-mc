# potion-contents Specification

## Purpose

药水的内容（哪种药水、另加的效果、颜色、名字）怎么登记、怎么写在物品上、怎么算颜色和起名字，以及瞬时效果和战利品函数。数值和写法照原版 26.3。

## Requirements

### Requirement: 登记药水

模组 SHALL 能在初始化时登记药水：路径、名字（翻译键的后半）、带的效果（种类、刻数、等级），照 26.3 `Potion`。id 是当前命名空间加路径。同一个 id 登记两次、路径不合法时启动 SHALL 失败，报错里有模组 id 和药水 id。

#### Scenario: 登记后按 id 找得到

- **WHEN** 测试模组 `rmc_test_a` 登记药水 `long_rush`，名字 `rush`，效果是速度 9600 刻等级 0
- **THEN** 按 `rmc_test_a:long_rush` 找得到它，名字是 `rush`，效果只有速度 9600 刻等级 0

#### Scenario: 同名登记两次启动失败

- **WHEN** 一个测试模组把药水 `twice` 登记了两次
- **THEN** 建事件总线返回错误，错误里有 `twice` 和模组 id

### Requirement: 药水内容的写法

物品组件 `minecraft:potion_contents` SHALL 照 `PotionContents.CODEC`：可以只写药水 id，也可以写 `potion`、`custom_color`、`custom_effects`、`custom_name`。命令里写的 SHALL 存成同一种写法，id 补全命名空间。没登记过的药水 SHALL 报错。存档里认不出的药水 SHALL 照原样留着，当成没有药水，读档不报错。

#### Scenario: 三种写法叠得到一起

- **WHEN** 用 `/give` 的写法各造一瓶 `potion[potion_contents="swiftness"]`、`potion[potion_contents="minecraft:swiftness"]`、`potion[potion_contents={potion:"swiftness"}]`
- **THEN** 三瓶的组件完全一样

#### Scenario: 没有这种药水

- **WHEN** 解析 `potion[potion_contents="nosuch"]`
- **THEN** 报错，报错里有 `minecraft:nosuch`

#### Scenario: 存档里认不出的药水

- **WHEN** 从存档的写法读一瓶 `{potion:"gone_mod:thing"}`，再写回存档
- **THEN** 写回去的和读进来的一样；它没有效果，颜色是 `0x385DC6`

### Requirement: 药水的颜色

颜色 SHALL 照 `PotionContents.getColor`：写了 `custom_color` 用它；否则把冒粒子的效果的颜色按（等级 + 1）加权，红绿蓝各自求整数平均；一个效果都没有时是 `0x385DC6`。

#### Scenario: 一种效果

- **WHEN** 算迅捷药水的颜色
- **THEN** 是 `0x33EBFF`

#### Scenario: 几种效果按等级加权

- **WHEN** 算神龟药水（缓慢等级 3、抗性提升等级 2）的颜色
- **THEN** 红绿蓝分别是 (4×0x8B+3×0x91)/7、(4×0xAF+3×0x46)/7、(4×0xE0+3×0xF0)/7 的整数部分

#### Scenario: 自定颜色

- **WHEN** 内容是迅捷加 `custom_color` 16711680
- **THEN** 颜色是 `0xFF0000`

#### Scenario: 水瓶

- **WHEN** 算水瓶的颜色
- **THEN** 是 `0x385DC6`

### Requirement: 瞬时效果

效果 SHALL 能是瞬时的（照 `MobEffect.isInstantaneous`）。喝药水这类直接作用的（`applyInstantaneousEffect`）SHALL 当场作用一次、不留在身上，作用时给等级和强度（0 到 1）。用 `/effect` 或者加效果的命令加到身上的（`LivingEntity.addEffect`）SHALL 照剩余刻数每刻作用一次（`InstantaneousMobEffect.shouldApplyEffectTickThisTick`）。`/effect give` 给瞬时效果时写的秒数 SHALL 当刻数用，没写是 1 刻。回调里 SHALL 查得到目标是不是治疗和伤害反过来的（实体标签 `inverted_healing_and_harm`）。

#### Scenario: 当场作用、不留在身上

- **WHEN** 对血量 10 的玩家直接作用瞬间治疗等级 0、强度 1
- **THEN** 血量是 14，身上没有瞬间治疗

#### Scenario: 加到身上的每刻作用

- **WHEN** 给血量 2 的玩家加 3 刻的瞬间治疗等级 0，走 5 刻
- **THEN** 作用了 3 次，血量是 14，身上没有瞬间治疗

#### Scenario: 亡灵反过来

- **WHEN** 给一只满血的僵尸加瞬间治疗等级 0，给一只血量 10 的僵尸加瞬间伤害等级 0
- **THEN** 第一只掉了血，第二只血量是 14

#### Scenario: 命令给瞬时效果

- **WHEN** 对血量 10 的玩家执行 `/effect give @s minecraft:instant_health 1 1`，走 1 刻
- **THEN** 血量是 18，身上没有瞬间治疗

### Requirement: 战利品函数设药水

登记过药水时，战利品函数 `minecraft:set_potion` SHALL 把 `id` 指的药水写进物品的药水内容；`minecraft:set_random_potion` SHALL 从 `options` 里等概率抽一种，没写 `options` 时从登记过的全部里抽。没有登记过药水时，两个函数的行为 SHALL 和原来一样。

#### Scenario: 设成指定的

- **WHEN** 物品是 `minecraft:potion`，函数是 `set_potion`，`id` 是 `minecraft:long_invisibility`
- **THEN** 得到的药水是 `minecraft:long_invisibility`，组件和 `/give` 造的一样

#### Scenario: 从标签里抽

- **WHEN** 物品是 `minecraft:tipped_arrow`，函数是 `set_random_potion`，`options` 是 `#minecraft:tradeable`，抽 2000 次
- **THEN** 每次都是标签里的，标签里的每一种都抽到过

### Requirement: 物品按内容起名字和摆放

物品行为 SHALL 能按一叠物品的内容给出名字的翻译键（照 `Item.getName(ItemStack)`）；玩家起过名的照旧优先，`item_name` 排在它后面（`PotionItem.getName` 不看 `item_name`）。物品行为 SHALL 能给出创造模式物品栏里摆哪几样；没给的照旧摆一个。

#### Scenario: 名字的先后

- **WHEN** 一瓶迅捷药水没起过名，另一瓶在铁砧上改名叫“快”
- **THEN** 第一瓶的名字取自 `item.minecraft.potion.effect.swiftness`，第二瓶是“快”
