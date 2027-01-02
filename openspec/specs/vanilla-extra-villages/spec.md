# vanilla-extra-villages Specification

## Purpose

原版扩展模组里的村庄：装上以后五种村庄和僵尸村庄照原版 26.3 长出来，箱子里有原版的战利品，存盘、暂停、再打开都不丢。结构怎么读、怎么放在 `vanilla-structures`。

## Requirements

### Requirement: 装上就有村庄

装了 `vanilla_extra` 的 `minecraft:normal` 世界 SHALL 启用 `minecraft:villages`，五种村庄和它们的僵尸村庄照 26.3 的位置、拼法、方块长出来。不装时 SHALL NOT 启用任何官方结构集。装上以前去过的列 SHALL 不变。

#### Scenario: 装和不装

- **WHEN** 同一个种子，装和不装 `vanilla_extra` 各建一个生成器
- **THEN** 装了的启用的结构集正好是 `minecraft:villages`、`minecraft:abandoned_camp`、`minecraft:ancient_cities`、`minecraft:shipwrecks`、`minecraft:buried_treasures`，不装的没有结构数据

#### Scenario: 五种都找得到

- **WHEN** 装了 `vanilla_extra`，对 `village_plains`、`village_desert`、`village_savanna`、`village_snowy`、`village_taiga` 各执行一次 `/locate structure`，在各自附近执行
- **THEN** 都成功；生成找到的起点碰到的列以后，村里有这一种的钟、路和至少一座房子的方块，没有一种方块因为引擎没有而跳过

#### Scenario: 和原版的区块一样

- **WHEN** 用种子 12345 启用上述五个结构集，生成从原版 26.3 导出过的那几个村庄区块
- **THEN** 村庄起点、各片和原版相同，结构那一步写的方块和原版逐格相同，每个容器的 `LootTableSeed` 和原版相同

#### Scenario: 僵尸村庄

- **WHEN** 沙漠、热带草原或针叶林的一个村庄，起点池抽到僵尸样子，生成它
- **THEN** 村里有蜘蛛网，没有门和火把（平原的僵尸村庄在原版里会经 `streets/turn_01` 接上普通的房子，雪原的中心不去火把，那两种不这样要求）

#### Scenario: 老世界装上

- **WHEN** 一个世界不装 `vanilla_extra` 时去过某个村庄起点所在的列，之后装上再开
- **THEN** 去过的列不变，没去过的列照有村庄的样子生成

### Requirement: 村庄箱子里的东西

村庄的箱子 SHALL 照模板的战利品表出东西：第一次打开或拆掉时才出，内容由世界种子决定。单人和专用服务端 SHALL 一样。

#### Scenario: 第一次打开

- **WHEN** 走到一个新生成的村庄，打开一个箱子
- **THEN** 里面是照它的战利品表（`minecraft:chests/village/` 下的）和种子出的东西，同一个种子的另一个新世界里同一个箱子相同

#### Scenario: 存盘再开

- **WHEN** 生成村庄以后没开箱子就存盘退出，重开世界再打开它
- **THEN** 里面和不退出直接打开时相同；拿走东西、存盘再开以后，拿走的不会回来

#### Scenario: 暂停时生成的村庄

- **WHEN** 单人开着暂停菜单，村庄的列这时才生成好，不关菜单就存盘退出，重开世界打开那里的箱子
- **THEN** 里面和没停过、没退出过的世界里相同
