# ls-spooky-foods Specification

## Purpose

试点模组 Spooky Foods 1.0.3（模组 id `ls_spooky_foods`，26.3 NeoForge 版）移植成 Rust 模组以后的行为：注册哪 14 种食物、各自的食物数值、吃完换成什么、吃完得到哪些药水效果。数值都照这个版本 jar 里的字节码。吃完以后的生成生物、爆炸、粒子和声音没有移植，不在本能力里。

## Requirements

### Requirement: 模组和物品注册

模组列表里 SHALL 有 `ls_spooky_foods`，默认不装，版本 `1.0.3`。它 SHALL 注册 14 个物品：`ashen_apple`、`creeper_cake`、`ender_egg`、`fireball_lollipop`、`frozen_rotten_flesh`、`magma_cookie`、`mud_bread`、`phantom_ghast_drink`、`rotten_apple`、`sculk_steak`、`skeleton_bone_broth`、`slimy_honeycomb`、`spider_eye_soup`、`spoiled_chicken_bowl`，名字都带 `ls_spooky_foods:` 前缀。物品的模型、贴图、名字 SHALL 从 `run/mods/` 里这个模组的 jar 读。创造模式物品栏 SHALL 有它的一页，标题翻译键 `item_group.ls_spooky_foods.spooky_foods`，物品顺序照 jar 里 `LsSpookyFoodsModTabs` 的先后。

#### Scenario: 模组列表里有它

- **WHEN** 带 `--mods ls_spooky_foods` 启动
- **THEN** 模组列表里有 id 是 `ls_spooky_foods`、版本是 `1.0.3` 的一项

#### Scenario: 14 个物品都查得到

- **WHEN** 启动完成
- **THEN** 上面 14 个名字（带 `ls_spooky_foods:` 前缀）都查得到物品，`ls_spooky_foods:` 命名空间下一共 14 个物品

#### Scenario: 最多叠多少

- **WHEN** 查 14 个物品最多叠多少
- **THEN** `creeper_cake`、`phantom_ghast_drink`、`skeleton_bone_broth`、`spider_eye_soup`、`spoiled_chicken_bowl` 是 1，`ender_egg` 是 16，其余 8 个是 64

#### Scenario: 创造模式物品页

- **WHEN** 打开创造模式物品栏
- **THEN** 有一页的标题翻译键是 `item_group.ls_spooky_foods.spooky_foods`，里面正好是这 14 个物品，前 7 个依次是 `spider_eye_soup`、`creeper_cake`、`rotten_apple`、`slimy_honeycomb`、`skeleton_bone_broth`、`ashen_apple`、`magma_cookie`

#### Scenario: 模型、贴图和名字从 jar 读

- **WHEN** `run/mods/` 里有 `ls_spooky_foods-1.0.3-neoforge-26.3.jar`，启动完成
- **THEN** 14 个物品各自的物品模型和贴图都读到了（没有一个显示成缺失贴图），`ls_spooky_foods:ashen_apple` 的英文名字和 jar 里 `en_us.json` 的 `item.ls_spooky_foods.ashen_apple` 相同

### Requirement: 食物数值

14 个物品的营养、饱和系数、是否不饿也能吃、吃的时长 SHALL 和 jar 里各物品类构造函数写的 `FoodProperties.Builder`、`Consumable` 一样。只有 `phantom_ghast_drink` 不饿也能吃；只有 `spider_eye_soup` 写了时长（1.5 秒，30 刻），其余是默认的 32 刻。

#### Scenario: 营养和饱和系数

- **WHEN** 查 14 个物品的食物数值
- **THEN** 营养和饱和系数依次是：`ashen_apple` 4 和 1.2；`creeper_cake` 14 和 5.0；`ender_egg` 5 和 1.5；`fireball_lollipop` 4 和 0.7；`frozen_rotten_flesh` 4 和 0.8；`magma_cookie` 3 和 0.6；`mud_bread` 6 和 5.5；`phantom_ghast_drink` 3 和 0.8；`rotten_apple` 2 和 0.8；`sculk_steak` 12 和 12.0；`skeleton_bone_broth` 6 和 7.2；`slimy_honeycomb` 4 和 1.0；`spider_eye_soup` 4 和 1.2；`spoiled_chicken_bowl` 4 和 0.8

#### Scenario: 吃岩浆曲奇

- **WHEN** 饥饿值 10、饱和 0 的生存玩家吃完一个 `ls_spooky_foods:magma_cookie`
- **THEN** 玩家饥饿值是 13，饱和是 3.6

#### Scenario: 吃幽匿牛排时饱和封顶

- **WHEN** 饥饿值 0、饱和 0 的生存玩家吃完一个 `ls_spooky_foods:sculk_steak`
- **THEN** 玩家饥饿值是 12，饱和是 12

#### Scenario: 幻翼恶魂饮料不饿也能喝

- **WHEN** 饥饿值 20 的生存玩家拿着 `ls_spooky_foods:phantom_ghast_drink` 按住使用键 40 刻
- **THEN** 喝完了：手里不再是 `phantom_ghast_drink`

#### Scenario: 其余的不饿吃不了

- **WHEN** 饥饿值 20 的生存玩家拿着 `ls_spooky_foods:ashen_apple` 按住使用键 40 刻
- **THEN** 手里数量不变

#### Scenario: 蜘蛛眼汤吃 30 刻

- **WHEN** 两个状态相同的世界里，饥饿值 10 的玩家在同一刻分别开始吃 `ls_spooky_foods:spider_eye_soup` 和 `minecraft:bread`
- **THEN** 蜘蛛眼汤比面包早 2 刻吃完

### Requirement: 吃完换成的物品

`phantom_ghast_drink` 吃完 SHALL 换成 `minecraft:glass_bottle`，`skeleton_bone_broth` 和 `spider_eye_soup` 吃完 SHALL 换成 `minecraft:bowl`（照各物品类里的 `usingConvertsTo`）。其余 11 个（包括 `spoiled_chicken_bowl`）吃完 SHALL NOT 换成别的物品。

#### Scenario: 饮料喝完剩玻璃瓶

- **WHEN** 生存玩家喝完手里的 1 个 `ls_spooky_foods:phantom_ghast_drink`
- **THEN** 手里这一格是 1 个 `minecraft:glass_bottle`

#### Scenario: 骨头汤吃完剩碗

- **WHEN** 饥饿值 10 的生存玩家吃完手里的 1 个 `ls_spooky_foods:skeleton_bone_broth`
- **THEN** 手里这一格是 1 个 `minecraft:bowl`

#### Scenario: 变质鸡肉碗吃完不剩碗

- **WHEN** 饥饿值 10 的生存玩家吃完手里的 1 个 `ls_spooky_foods:spoiled_chicken_bowl`
- **THEN** 手里这一格是空的，背包里没有多出 `minecraft:bowl`

### Requirement: 吃完得到的药水效果

每个物品吃完时，jar 里它的“吃完”过程类给玩家加的药水效果 SHALL 照样加上：效果种类、时长、amplifier 和概率都照字节码。过程里的 `Math.random()` 换成物品行为的确定随机数。过程里药水效果以外的分支（生成生物、爆炸、粒子、声音）没有移植。

#### Scenario: 灰烬苹果给抗火

- **WHEN** 饥饿值 10 的生存玩家吃完一个 `ls_spooky_foods:ashen_apple`
- **THEN** 玩家身上有抗火，剩余 400 刻，amplifier 是 1

#### Scenario: 灰烬苹果三成概率中毒

- **WHEN** 用固定的种子让玩家吃 1000 次 `ls_spooky_foods:ashen_apple`，每次吃之前清掉身上的效果、把饥饿值设回 10，记下吃完后有没有中毒
- **THEN** 中毒的次数在 240 到 360 之间；每次中毒都是剩余 140 刻、amplifier 1

#### Scenario: 苦力怕蛋糕给抗性提升

- **WHEN** 饥饿值 0 的生存玩家吃完一个 `ls_spooky_foods:creeper_cake`
- **THEN** 玩家身上有抗性提升，剩余 60 刻，amplifier 是 10

#### Scenario: 幽匿牛排给生命恢复

- **WHEN** 饥饿值 0 的生存玩家吃完一个 `ls_spooky_foods:sculk_steak`
- **THEN** 玩家身上有生命恢复，剩余 200 刻，amplifier 是 0

#### Scenario: 14 个物品的必得效果和对照表一致

- **WHEN** 逐个吃完 14 个物品，每次吃之前清掉身上的效果
- **THEN** 每个物品吃完后玩家身上必得的效果（种类、时长、amplifier）和测试里的对照表一致；对照表每一行注明出自 jar 里哪个过程类
