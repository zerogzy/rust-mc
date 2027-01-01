# vanilla-extra-maps Specification

## Purpose

原版扩展模组 `vanilla_extra` 的探险地图：16 种地图物品、战利品函数 `exploration_map` 找最近的结构并做出地图、图上水陆的轮廓、同一座结构只给一次，照原版 26.3 的 `ExplorationMapFunction` 和 `MapItem`。标记怎么发给客户端在 `map-sync`。

## Requirements

### Requirement: 探险地图的物品

装了 `vanilla_extra` 时 SHALL 有 26.3 的 16 种探险地图：`abandoned_camp_map`、`buried_ancient_city_map`、`buried_mineshaft_map`、`buried_treasure_map`、`buried_trial_chambers_map`、`desert_pyramid_map`、`desert_village_map`、`jungle_pyramid_map`、`ocean_monument_map`、`plains_village_map`、`savanna_village_map`、`snowy_village_map`、`swamp_hut_map`、`taiga_village_map`、`warm_ocean_ruins_map`、`woodland_mansion_map`。它们 SHALL 和已填地图一样：叠 64 个、拿在手里展开并接着画、挂进展示框画出来、提示框写编号。没有编号的地图（探险地图和已填地图）拿在手里时 SHALL NOT 展开，画成普通物品。

#### Scenario: 没有编号的

- **WHEN** 拿着刚 `/give` 来的 `plains_village_map`，再换成刚 `/give` 来的 `filled_map`
- **THEN** 第一人称里都是一件普通物品，没有双手展开的图

#### Scenario: 拿在手里

- **WHEN** 拿着一张带编号的 `plains_village_map` 站 20 刻
- **THEN** 客户端收到这张图，人周围画上了地形，图上有玩家的标记

#### Scenario: 展示框

- **WHEN** 把它挂进展示框
- **THEN** 框里画的是这张图，占满一整格

#### Scenario: 没装模组

- **WHEN** 没装 `vanilla_extra`
- **THEN** 没有这 16 种物品

### Requirement: 复制、锁住探险地图

制图台 SHALL 能复制、锁住探险地图，工作台 SHALL 能用空地图复制它们（物品标签 `clonable_maps`），两处都 SHALL NOT 能放大它们（标签 `extendable_maps` 里只有 `filled_map`）。

#### Scenario: 制图台

- **WHEN** 在制图台分别给它加纸、玻璃板、空地图
- **THEN** 加纸没有结果；加玻璃板得到锁住的同一种物品；加空地图得到两张同编号的

#### Scenario: 工作台

- **WHEN** 在工作台把它和两张空地图放在一起，再把它放在中间、周围放 8 张纸
- **THEN** 前一次得到三张同编号的，后一次没有结果

#### Scenario: 没有编号的也能在工作台复制

- **WHEN** 在工作台把一张没有编号的 `plains_village_map` 和一张空地图放在一起；再换成没有编号的 `filled_map`；再把没有编号的 `filled_map` 放在中间、周围放 8 张纸
- **THEN** 前两次各得到两张没有编号的同种地图，第三次没有结果

### Requirement: 探险地图指向结构

战利品函数 `exploration_map` SHALL 照 26.3 `ExplorationMapFunction`：从战利品的位置起，在 `search_radius` 圈里找 `destination` 中最近的结构，把物品换成一张新图：以结构为准对齐、比例 `zoom`（默认 2）、不限距离，目标处有 `decoration`（默认 `mansion`）的标记。没有位置、找不到、世界没有结构时物品 SHALL 原样返回。

#### Scenario: 指着最近的村庄

- **WHEN** 启用村庄的世界里，用 `destination` 是 `#minecraft:on_plains_village_maps` 的函数处理一张 `plains_village_map`
- **THEN** 它有了编号；图的中心、比例和用同一个位置 `createFresh` 的一样；标记的坐标等于 `/locate structure #minecraft:on_plains_village_maps` 报的位置

#### Scenario: 找不到就没有

- **WHEN** 用 `chests/shipwreck_map` 掷一次，世界里没有启用埋藏的宝藏
- **THEN** 掷出来的东西里没有 `buried_treasure_map`，别的照常

#### Scenario: 参数

- **WHEN** `zoom` 写 1、`decoration` 写 `minecraft:red_x`
- **THEN** 图的比例是 1，标记是红叉

### Requirement: 同一座结构只给一次

`skip_existing_chunks` 为真（默认）时，函数 SHALL 先把战利品所在的那座结构记成找过的，再找最近的、没记过的，并把它记上；几个结构集在同一圈各找到一座时，没选中的 SHALL 也记上。为假时 SHALL NOT 看也不记。记过的 SHALL 随存档；没有这一项的旧存档 SHALL 当一座都没记过。`/locate` SHALL NOT 受影响。

#### Scenario: 连着两次

- **WHEN** 在同一个位置连着处理两张，`skip_existing_chunks` 是真
- **THEN** 两张指着不同的村庄，第二座是 `findNearestMapStructure` 跳过第一座以后找到的那座，不在更靠里的圈上（同一圈里先碰到先算，第二座的直线距离可以更近）

#### Scenario: 就在村庄里

- **WHEN** 战利品的位置在一座平原村庄的包围盒里
- **THEN** 图指着的不是这一座

#### Scenario: 没选中的也记上

- **WHEN** `destination` 里的两种结构分在两个启用了的结构集里，同一圈各有一座
- **THEN** 图指着近的那座，两座都记成找过的

#### Scenario: 为假

- **WHEN** 同样的两次，`skip_existing_chunks` 是假
- **THEN** 两张指着同一座

#### Scenario: 存盘再开

- **WHEN** 处理一次，存盘再打开，再处理一次
- **THEN** 第二张指着另一座

### Requirement: 水陆的轮廓

新的探险地图 SHALL 先按海平面的群系画好水陆轮廓（`MapItem.renderBiomePreviewMap`）：水里是一条隔一条的橙色横线，挨着岸的水是整片橙色，挨着水的陆地是棕色，再往里的陆地空着，最外一圈不画。拿着它走到的地方 SHALL 照常画成真正的地形。

#### Scenario: 和原版的算法一样

- **WHEN** 用一张固定的水陆图（一半水、一个小岛、一条一格宽的河）算颜色
- **THEN** 每个像素和照 `renderBiomePreviewMap` 手算的一样

#### Scenario: 走过去以后

- **WHEN** 拿着新图站在图里 20 刻
- **THEN** 人周围的像素换成了地形的颜色，远处的轮廓不变
