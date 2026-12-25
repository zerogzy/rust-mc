# 结构接进游戏（terrain-structures）

## Why

拼图式结构的算法（`crates/structure`，变更 `structure-jigsaw`）已经和原版对过，但没有接进游戏：原版世界里不生成任何结构，也没有 `/locate`、`/place`。用户 2026-12-24 定了三条：拼图式结构要开发进来；结构怎么改地形照原版（`Beardifier`）；装卸结构数据包以后老世界照原版（结构只在区块第一次生成时决定，生成过的区块不再变，卸包后已经生成的方块留着）。这一步把数据包和模组 jar 里的拼图式结构生成到 `minecraft:normal` 的世界里。

## What Changes

- **读数据**：建原版世界的生成器时，读世界目录 `datapacks/` 下的包、装上的模组 jar 和官方 jar 里的结构数据（结构、结构集、模板池、处理器列表、模板）。官方 jar 里的结构集一个都不启用（一张"启用哪些官方结构集"的表，现在是空的）；数据包和模组 jar 里的结构集都启用。类型不是 `minecraft:jigsaw` 的结构照旧只留 id，抽到它时没有起点。
- **结构起点**：照原版 `ChunkGenerator.createStructures` 的次序算：先按群系去掉不可能的结构集，集里已经有起点的跳过，随机分布和同心环两种放法，种子和盐照原版。起点只由种子和位置决定，算出来缓存，不存档。
- **放进世界**：一列第一次生成时，把包围盒伸到这一列的结构片写进去；这一列和"没有结构时"的差别（结构的方块、被 `Beardifier` 改过的地形、因此挪了位置的地物）作为改动记进存档，和玩家的改动存在同一处。以后再读这一列，就是没有结构的地形加上存下来的改动。
- **改地形**：`Beardifier` 接进 `minecraft:normal` 的最终密度，`terrain_adaptation` 的 `none`、`bury`、`beard_thin`、`beard_box`、`encapsulate` 都做，只影响结构附近的列。
- **地物看得见结构**：结构附近的区块装饰时，地形里已经有结构的方块，树不长进屋里。
- **引擎没有的方块**：那一格不放，保持地形原来的样子，按方块种类计数；**结构里的生物**：引擎有的种类在这一列第一次生成时放出来（只放一次），没有的跳过、按种类计数。箱子照模板放，里面是空的（引擎的战利品表没有箱子这个入口，记 `debt.md`）。
- **命令**：`/locate structure`、`/place structure`、`/place jigsaw`、`/place template`，照原版 `LocateCommand`、`PlaceCommand`。
- **远景**：细的两级（一格宽 1、2 格）里看得见没去过的地方的结构；粗的几级不画。
- **随机数合成一份**：`levelgen` 的旧式随机数改成用 `structure` 的那一份。
- **视图**：`structure:test`（仓库里自己写的数据包，方块数断言）、`structure:katters`（Katter's Structures，`/locate` 找最近的一个，传送过去截图）。

## 和原版不一样的（设计里定的）

- **起点不存档，结构的方块存成改动**。原版把起点和引用存在区块里，方块也整块存；这里存档只存改动，所以把结构造成的差别当改动存。效果和原版一样：去过的地方装包、卸包都不变。原版"认不出的结构起点丢掉并写日志"在这里没有对应的东西可丢（没存起点）；卸包后日志里不提。
- **结构在全部地物之前放**。原版每个装饰步骤里先放这一步的结构、再放这一步的地物；这里结构的方块在装饰之前就在地形里。差别只在"比结构早的步骤里的地物"（湖、石堆）：原版里它们先放、被结构盖住，这里它们看得见结构。
- **各区块各自装饰再叠**照旧（`vanilla-features`），所以结构边上的树、花草和原版不一定是同一棵。
- **镜像**：`/place template` 的 `mirror` 参数认，但不是 `none` 时报"还不支持"（方块状态的镜像没有做，要另外从原版导出对照）。要用户定做不做。
- `/locate structure` 的回答里坐标不能点（引擎的聊天文字没有点击）。

## Capabilities

### New Capabilities

- `vanilla-structures`：原版世界里数据包和模组 jar 的拼图式结构——读数据、起点、放进世界、改地形、存档、命令、远景、视图。

### Modified Capabilities

（没有。`vanilla-features`、`vanilla-terrain`、`mod-worldgen`、`vanilla-commands` 的现有需求不改；没有启用的结构集时，生成结果和现在逐方块相同。）

## Impact

- `crates/structure`：方块表搬进 `src`；读结构的 `step`、结构标签；起点原点可传入；给 `/locate`、`/place` 用的入口公开；注册表次序照原版（先比路径再比命名空间）。
- `crates/levelgen`：最终密度可加一项 `Beardifier`；任意一列的地面高度查询（不带 `Beardifier`）；装饰用的区块可以先写进结构的方块；旧式随机数用 `structure` 的。
- `crates/world`：`GeneratorContext` 带数据包路径；`vanilla` 生成器多一层"有结构"的缓存和 `structures(cx, cz)`；`Streamer` 在一列第一次生成时把结构的差别并进改动；`generated` 的名单里记启用的结构集。新依赖 `structure`。
- `crates/sim`、`crates/game`、`crates/client`：两条命令、世界接口多几个转发、建世界时先收集数据包路径、两个视图。
- 存档：格式不变（改动照旧存）。有结构的列存下来的改动会多（一个村庄几万格）。旧存档照样能读，去过的地方不会长出结构。
- 联机：结构的方块现在跟着改动走，记在 `debt.md`。
- 性能：没有启用的结构集时不多算；装 Katter's 以后的数字记进 `bench.md`。
