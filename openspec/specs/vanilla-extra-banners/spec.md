# vanilla-extra-banners Specification

## Purpose

原版扩展模组里的旗帜：图案层存在哪、怎么放和挖、旗面怎么飘、复制和洗掉图案、地图上的标记、生物和玩家戴着的样子、联机时别人看到什么。照原版 26.3。

## Requirements

### Requirement: 旗帜存着图案

装着 `vanilla_extra` 时，16 种立着的和 16 种贴墙的旗帜 SHALL 带方块实体，照 26.3 `BannerBlockEntity` 存图案层（图案 id、颜色）和自定义名字。放下、挖掉、创造模式中键 SHALL 带着图案和名字。

#### Scenario: 放下再挖掉

- **WHEN** 把一面叫"家"、有红色 `minecraft:creeper` 和黑色 `minecraft:border` 两层的白旗放在地上，再挖掉
- **THEN** 掉一面白旗，`minecraft:banner_patterns` 是这两层、次序不变，名字是"家"

#### Scenario: 贴墙的也带

- **WHEN** 同一面旗放在墙的侧面，再用中键取
- **THEN** 方块是 `white_wall_banner`，取到的白旗带着同样的两层

#### Scenario: 贴墙的挖掉

- **WHEN** 生存模式把同一面贴墙的旗挖掉
- **THEN** 掉一面白旗，图案和名字都在；贴墙的火把、告示牌挖掉也各掉一个

#### Scenario: 挖掉时只留战利品表列的组件

- **WHEN** 一面带两层图案、又带 `minecraft:lore` 的白旗，放下再挖掉
- **THEN** 掉的白旗有那两层，没有 `minecraft:lore`；创造模式中键取到的两样都有

#### Scenario: 创造模式中键选取

- **WHEN** 背包里有一面空白的白旗，创造模式中键一面有图案的白旗
- **THEN** 手里是有图案的那面，空白的还在原来那格

#### Scenario: 命令

- **WHEN** 执行 `/setblock ~ ~ ~ white_banner{patterns:[{pattern:"minecraft:creeper",color:"red"}]}`
- **THEN** 方块实体里有这一层；`/data get block` 的 `id` 是 `minecraft:banner`、`patterns` 里有这一层；`execute if block` 写同样的 `patterns` 时成立。再对这一格执行 `/setblock ~ ~ ~ red_banner strict`，图案是空的

#### Scenario: 存档

- **WHEN** 放下带两层的旗帜，存档，再读回来
- **THEN** 方块实体里的两层和名字与存之前一样

#### Scenario: 旧存档里的旗帜

- **WHEN** 读一个没有旗帜方块实体数据的旧存档
- **THEN** 每面旗帜都有方块实体，图案是空的，方块状态不变

#### Scenario: 没装模组

- **WHEN** 不装 `vanilla_extra`，放下白旗
- **THEN** 没有方块实体，照旧画烘好的模型

#### Scenario: 联机

- **WHEN** 专用服务器上一个玩家放下带两层的旗帜，另一个玩家在 16 格外
- **THEN** 另一个玩家的客户端里这一格的方块实体有同样的两层

### Requirement: 图案物品

SHALL 有 10 种旗帜图案物品，照 26.3 的堆叠上限 1、稀有度和 `provides_banner_patterns`。图案 SHALL 从官方 jar 的 `data/minecraft/banner_pattern` 读。

#### Scenario: 名字和稀有度

- **WHEN** 查 `creeper`、`skull`、`flower`、`mojang`、`globe`、`piglin`、`flow`、`guster`、`field_masoned`、`bordure_indented` 加 `_banner_pattern`
- **THEN** 都查得到，最多叠 1 个，稀有度与 `crates/sim/data/vanilla_components.txt` 一致

#### Scenario: 每种图案都有贴图

- **WHEN** 读官方 jar 里的全部图案
- **THEN** 每个图案的 `textures/entity/banner/<名字>.png` 都读得到，`no_item_required` 标签里正好 32 个

### Requirement: 提示框

旗帜的提示框 SHALL 照 `BannerPatternLayers.addToTooltip` 用灰字列出图案，最多 6 行。

#### Scenario: 八层只列六行

- **WHEN** 看一面有 8 层图案的旗帜
- **THEN** 提示框里有 6 行图案，是最先的 6 层

### Requirement: 复制旗帜

合成格里正好一面有图案（1 到 6 层）、一面没有图案的同色旗帜时，SHALL 合出一面同样图案的旗帜，有图案的那面 SHALL 留在格子里（`BannerDuplicateRecipe`）。

#### Scenario: 复制

- **WHEN** 放一面 3 层的白旗和一面空白的白旗，取走产物
- **THEN** 产物是 1 面 3 层的白旗，格子里剩下那面 3 层的，空白的没了

#### Scenario: 用合成器复制

- **WHEN** 合成器里放一面 3 层的白旗和一面空白的白旗，给一次红石信号
- **THEN** 一共吐出 2 面 3 层的白旗，合成器里空了

#### Scenario: 合不出来

- **WHEN** 两面颜色不同；或者两面都有图案；或者两面都空白；或者有图案的那面是 7 层
- **THEN** 没有产物

### Requirement: 在炼药锅里洗

拿着有图案的旗帜右键有水的炼药锅，SHALL 去掉最上面一层、水少一级（`CauldronInteractions.bannerInteraction`）；没有图案时 SHALL 不动锅里的水，照平常放旗帜。

#### Scenario: 洗掉一层

- **WHEN** 生存模式拿着 2 面叠在一起的 3 层旗帜右键 3 级的水锅
- **THEN** 手里剩 1 面 3 层的，物品栏里多 1 面 2 层的（留着最先的两层），水是 2 级

#### Scenario: 没有图案

- **WHEN** 拿着空白的白旗右键 3 级水锅的顶面，锅上面是空的
- **THEN** 水还是 3 级，没有别的旗帜进物品栏；能不能立在锅上照 `BannerBlock.canSurvive`

### Requirement: 旗面飘动

旗帜 SHALL 由渲染器照 26.3 `BannerRenderer` 画：旗面转角是 `(-0.0125 + 0.01 × cos(2π × phase)) × π`，`phase` 由位置和世界时间算，100 刻一圈；图案按层的次序从下往上盖，最多画 16 层。

#### Scenario: 一圈 100 刻

- **WHEN** 算 (0, 0, 0) 处的旗在世界时间 0、25、50、100 刻的转角
- **THEN** 除以 π 分别是 -0.0025、-0.0125、-0.0225、-0.0025（误差 0.00001 以内）

#### Scenario: 位置错开

- **WHEN** 同一刻算 (0, 0, 0) 和 (1, 0, 0) 两处
- **THEN** 后者的 `phase` 比前者多 0.07（满一圈归零）

#### Scenario: 画面

- **WHEN** 端到端：白底红色苦力怕、立着和贴墙各一面，2 秒里连拍 8 帧，近景和 20 格外各看一遍
- **THEN** 旗面在动、旗杆不动；图案颜色和次序对，没有闪烁的破面；手里、物品栏里的旗帜图案一样

### Requirement: 头上的旗帜

玩家和生物头上戴着旗帜时 SHALL 照 `template_banner` 的 `head` 摆法画在头上，带图案。

#### Scenario: 不祥旗帜

- **WHEN** 取不祥旗帜
- **THEN** 是白旗，8 层依次是青色 `rhombus`、淡灰 `stripe_bottom`、灰 `stripe_center`、淡灰 `border`、黑 `stripe_middle`、淡灰 `half_horizontal`、淡灰 `circle`、黑 `border`；稀有度是 uncommon，提示框里不列图案

#### Scenario: 生物戴着

- **WHEN** 端到端：专用服务器上一只头上戴着不祥旗帜的僵尸走动，连拍 8 帧
- **THEN** 客户端里旗帜带着 8 层图案，跟着头转，不脱开、不穿进身体

### Requirement: 地图上的旗帜

拿着已填的地图右键旗帜 SHALL 照 `MapItemSavedData.toggleBanner` 加一个同色的标记，带旗帜的名字；再右键一次 SHALL 去掉。标记 SHALL 随存档。

#### Scenario: 加上再去掉

- **WHEN** 拿着地图右键图内一面叫"家"的红旗两次
- **THEN** 第一次后图上有一个 `red_banner` 标记，名字是"家"；第二次后没有了

#### Scenario: 旗帜没了

- **WHEN** 加上标记以后挖掉旗帜，拿着地图在附近走，直到那一格重新画过
- **THEN** 标记没有了

#### Scenario: 图外的

- **WHEN** 右键的旗帜离图中心超过 63 像素
- **THEN** 不加标记
