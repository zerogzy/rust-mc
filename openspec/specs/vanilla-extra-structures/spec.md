# vanilla-extra-structures Specification

## Purpose

规定原版扩展模组启用的结构集和相关方块、物品的行为。说明灵魂火、灵魂灯笼、磨制玄武岩和岩浆块在结构内生成和玩家交互时应有的表现。

## Requirements

### Requirement: 启用的结构集

装了 `vanilla_extra` 的世界 SHALL 生成官方的 `villages`、`abandoned_camp`、`ancient_cities`、`shipwrecks`、`buried_treasures`，别的官方结构集不启用；没装时一个都没有。去过的区块 SHALL 不变。

#### Scenario: 五个结构集

- **WHEN** 装着和不装 `vanilla_extra` 各建一个生成器
- **THEN** 前一个启用的正好是这五个，没有警告；后一个没有结构数据

#### Scenario: 营地和原版一样

- **WHEN** 种子 12345，取不少于 3 处废弃营地，生成它们盖到的列
- **THEN** 起点、每片的包围盒、逐格方块、容器的 `LootTableSeed` 和原版 26.3 导出的相同

#### Scenario: 远古城市和原版一样

- **WHEN** 种子 12345，取一座远古城市，生成它盖到的列
- **THEN** 起点、每片的包围盒、逐格方块、容器的 `LootTableSeed` 和原版 26.3 导出的相同；生成器的计数里没有引擎缺的方块

#### Scenario: 远古城市里不刷怪

- **WHEN** 在远古城市的包围盒里问每一类的自然生成名单
- **THEN** 八类都是空的，和 `ancient_city.json` 的 `spawn_overrides` 一样；盒子外面照群系

#### Scenario: 藏宝图

- **WHEN** 用 `chests/shipwreck_map` 掷出一张 `buried_treasure_map`
- **THEN** 它指着 `/locate structure minecraft:buried_treasure` 报的位置，标记是红叉

### Requirement: 灵魂火

`vanilla_extra` SHALL 有 `soul_fire`，照 26.3 `SoulFireBlock`：亮度 10，没有碰撞，只能在 `#minecraft:soul_fire_base_blocks` 上，下面换成别的就消失，不蔓延、不自己熄灭；站在里面的玩家和生物每次受 2 点火伤害并着火。在这个标签的方块上点火 SHALL 点出灵魂火，在别的方块上仍是普通的火。

#### Scenario: 点出哪种火

- **WHEN** 用打火石点灵魂沙的顶面，和点石头的顶面
- **THEN** 前一个出 `soul_fire`，后一个出 `fire`

#### Scenario: 下面换掉

- **WHEN** 灵魂火下面的灵魂沙换成石头
- **THEN** 灵魂火没了，不掉东西

#### Scenario: 烧到人

- **WHEN** 生存模式、满血、没有盔甲的玩家站进灵魂火，和站进普通的火
- **THEN** 第一次受伤分别是 2 点和 1 点，都着火；有抗火效果的不受伤

### Requirement: 灵魂灯笼

`vanilla_extra` SHALL 有 `soul_lantern`，照 26.3 `LanternBlock`：亮度 10，硬度 3.5，能含水；放的时候在上下两面里先试视线偏向的那一面，向上是挂着的，站不住再试另一面，都不行就放不下；支撑没了就掉下来。

#### Scenario: 挂着和立着

- **WHEN** 上下都有石头的一格里，抬头放和低头放；再在只有下面有石头的一格里抬头放
- **THEN** `hanging` 分别是 true、false、false，两种的形状和引擎里提灯的相同

#### Scenario: 支撑没了

- **WHEN** 拆掉挂着它的石头
- **THEN** 它没了，掉一个 `soul_lantern`

### Requirement: 磨制玄武岩和岩浆块

`vanilla_extra` SHALL 有 `polished_basalt`（沿放的那一面定 `axis`，硬度 1.25、抗爆 4.2，要用镐）和 `magma_block`（亮度 3，硬度 0.5，要用镐），照 26.3 `Blocks`、`MagmaBlock`：不潜行的活物站在岩浆块上每次受 1 点 `hot_floor` 伤害，潜行的、免疫火的不受。

#### Scenario: 轴向

- **WHEN** 对着东面放一块磨制玄武岩，和对着顶面放
- **THEN** `axis` 分别是 `x` 和 `y`

#### Scenario: 烫脚

- **WHEN** 生存模式的玩家站在岩浆块上，和潜行站在上面，各 40 刻
- **THEN** 前一个受了伤，每次 1 点，死亡原因是 `hot_floor`；后一个没受伤

#### Scenario: 生物也烫

- **WHEN** 一头牛和一只免疫火的生物各站在岩浆块上 40 刻
- **THEN** 牛受了伤，免火的没有
