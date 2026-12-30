# vanilla-extra-potions Specification

## Purpose

原版扩展模组里的药水、喷溅药水、滞留药水、药箭、水瓶和酿造材料：有哪些、摆在哪、提示文字、怎么喝。照原版 26.3。

## Requirements

### Requirement: 药水和物品

装上 `vanilla_extra` 时 SHALL 有 26.3 `Potions` 的 46 种药水，效果、刻数、等级逐条一样；有 `minecraft:potion`、`splash_potion`、`lingering_potion`（各最多叠 1 个）和 `tipped_arrow`（最多叠 64 个）。没装时 SHALL 查不到这些物品和药水。

#### Scenario: 46 种药水

- **WHEN** 装上模组，把登记的药水和 `Potions.java` 的表逐条比
- **THEN** 正好 46 种，每一种的名字、效果、刻数、等级都一样

#### Scenario: 创造模式物品栏

- **WHEN** 看“食物与饮品”页和“战斗用品”页
- **THEN** 食物页依次有药水、喷溅药水、滞留药水各 46 样，战斗页有药箭 46 样，次序和登记的次序一样

### Requirement: 酿造材料

模组 SHALL 有海龟鳞甲、地狱疣、荧石粉、兔子脚、闪烁的西瓜片这五种物品，名字挂在 `minecraft:` 下，最多叠 64 个，摆在创造模式的“原材料”页。它们的配方照官方 jar 里的。

#### Scenario: 材料拿得到

- **WHEN** 装着模组看“原材料”页
- **THEN** 五种都在，各一样，次序和原版一样

#### Scenario: 合成闪烁的西瓜片

- **WHEN** 八个金粒围着一个西瓜片合成
- **THEN** 得到一个闪烁的西瓜片

### Requirement: 骷髅变种掉药箭

流浪者、沼骸、焦骸被玩家打死时 SHALL 照官方 jar 的战利品表另外掉 0 或 1 支药箭，分别是迟缓、剧毒、虚弱的。

#### Scenario: 各掉各的

- **WHEN** 三种各被玩家打死 100 只，再各有 100 只不是玩家打死的
- **THEN** 玩家打死的大约一半掉一支药箭，药水分别是 `slowness`、`poison`、`weakness`；另外的都不掉

### Requirement: 兼容桥里的药水

走兼容桥的模组 SHALL 看得到物品装着哪种药水，也能建出装着指名药水的物品；放到手上、给玩家、掉在地上以后内容不丢。没装原版扩展模组时，`Items.POTION` 装水得到农夫琐事2 的水瓶，读它也得到水。

#### Scenario: 装着原版扩展模组

- **WHEN** 桥里的模组建一瓶水，放到手上、给玩家、掉在地上
- **THEN** 三处都是装着 `minecraft:water` 的 `minecraft:potion`，模组从手上读回来的也是

#### Scenario: 没装原版扩展模组

- **WHEN** 只装着农夫琐事2，桥里的模组做同样的事
- **THEN** 三处都是农夫琐事2 的水瓶，模组读到的内容是水

### Requirement: 底层缺的效果

装上模组时 SHALL 有瞬间治疗、瞬间伤害、蓄风、编织、渗浆、寄生六种效果，在 `minecraft` 名下，类别和颜色照 `MobEffects`。瞬间治疗加 4×2^等级 点血，瞬间伤害扣 6×2^等级 点魔法伤害；作用时强度不是 1 的，乘上强度再四舍五入（照 `HealOrHarmMobEffect`）。

#### Scenario: 类别和颜色

- **WHEN** 查这六种效果
- **THEN** 瞬间治疗是有益、16262179，瞬间伤害有害、11101546，蓄风有害、12438015，编织有害、7891290，渗浆有害、10092451，寄生有害、9214860

#### Scenario: 瞬间伤害

- **WHEN** 血量 20、没穿盔甲的生存玩家得到瞬间伤害等级 1
- **THEN** 血量是 8

### Requirement: 喝药水

对空按住右键 SHALL 喝药水，喝 32 刻，不饿也能喝。喝完 SHALL 得到药水的全部效果，手上换成玻璃瓶；创造模式得到效果、药水不变。没喝完松手 SHALL 什么都不发生。

#### Scenario: 喝下迅捷药水

- **WHEN** 不饿的生存玩家拿着一瓶迅捷药水按住右键 32 刻
- **THEN** 身上有速度 3600 刻（允许少走过的刻数）等级 0，手上是一个玻璃瓶

#### Scenario: 几种效果一起

- **WHEN** 喝完一瓶神龟药水
- **THEN** 身上有缓慢等级 3 和抗性提升等级 2，刻数都是 400

#### Scenario: 治疗药水

- **WHEN** 血量 5 的生存玩家喝完一瓶强效治疗药水
- **THEN** 血量是 13，身上没有效果

#### Scenario: 中途松手

- **WHEN** 按住右键 20 刻后松手
- **THEN** 手上还是那瓶药水，身上没有效果

#### Scenario: 创造模式

- **WHEN** 创造模式的玩家喝完一瓶夜视药水
- **THEN** 身上有夜视，手上还是那瓶药水

### Requirement: 装水和倒水

玻璃瓶对着水源右键 SHALL 装成水瓶（水的药水），水不少。对着有水的炼药锅，玻璃瓶装成水瓶、水位降一格，降完是空炼药锅；水瓶倒进空的或没满的炼药锅，水位升一格，手上换成玻璃瓶；满了的倒不进。别的药水 SHALL NOT 倒得进炼药锅。照 `BottleItem`、`CauldronInteractions`。

#### Scenario: 从水里装

- **WHEN** 生存玩家拿着 3 个玻璃瓶对着水源右键
- **THEN** 手上剩 2 个玻璃瓶，物品栏里多一瓶水的药水，水还在

#### Scenario: 从炼药锅装

- **WHEN** 拿玻璃瓶右键水位 1 的炼药锅
- **THEN** 得到水瓶，炼药锅空了

#### Scenario: 倒进炼药锅

- **WHEN** 拿水瓶依次右键空炼药锅、水位 2 的、水位 3 的
- **THEN** 前两个的水位变成 1 和 3，手上变成玻璃瓶；水位 3 的没变，水瓶还在

#### Scenario: 别的药水倒不进

- **WHEN** 拿迅捷药水右键空炼药锅
- **THEN** 炼药锅还是空的

### Requirement: 水瓶浇土

拿水瓶右键泥土、砂土、缠根泥土（标签 `convertible_to_mud`）的侧面或顶面 SHALL 把它变成泥巴，手上换成玻璃瓶；点底面不变。照 `PotionItem.useOn`。

#### Scenario: 变成泥巴

- **WHEN** 拿水瓶右键泥土的顶面
- **THEN** 那格是泥巴，手上是玻璃瓶

#### Scenario: 点底面、用别的药水

- **WHEN** 拿水瓶右键泥土的底面，再拿粗制的药水右键它的顶面
- **THEN** 两次都还是泥土

### Requirement: 名字、提示和颜色

四种物品的名字 SHALL 是 `item.minecraft.<物品>.effect.<药水名>`；没有药水的是 `…effect.empty`。提示文字 SHALL 照 `addPotionTooltip`：每种效果一行，等级大于 0 的带等级，长于 20 刻的带时长（滞留药水按 1/4、药箭按 1/8 折算），有益的蓝色、有害的红色；没有效果的是一行灰色的 `effect.none`；带属性修饰的后面空一行，再列“生效后”和每条属性。瓶里和箭头的颜色 SHALL 是药水的颜色。

#### Scenario: 名字

- **WHEN** 看长效迅捷药水、喷溅型的水瓶和剧毒之箭的名字
- **THEN** 翻译键分别是 `item.minecraft.potion.effect.swiftness`、`item.minecraft.splash_potion.effect.water`、`item.minecraft.tipped_arrow.effect.poison`

#### Scenario: 提示文字

- **WHEN** 看强效迅捷药水的提示
- **THEN** 第一行是速度、等级 II、01:30，蓝色；后面有空行、“生效后”、速度 +40%

#### Scenario: 时长折算

- **WHEN** 看迅捷的滞留药水和药箭的提示
- **THEN** 时长分别是 00:45 和 00:22

#### Scenario: 画出来的颜色

- **WHEN** 截图看物品栏和手里的迅捷药水、治疗药水、水瓶
- **THEN** 瓶里的颜色分别是 `0x33EBFF`、`0xF82423`、`0x385DC6` 的色调，瓶身不染色

### Requirement: 药水随存档和联机

药水内容 SHALL 随物品存档，读回来一样；专用服务器上别的客户端 SHALL 收到同样的内容，手里、地上看到的颜色一样。

#### Scenario: 存了再读

- **WHEN** 背包里有长效夜视药水和带 `custom_color`、`custom_effects` 的药水，存档再读回来
- **THEN** 两瓶的药水内容和存之前一样

#### Scenario: 联机

- **WHEN** 专用服务器上甲拿着治疗药水站在乙旁边
- **THEN** 乙收到的甲手上的物品，药水内容是 `minecraft:healing`
