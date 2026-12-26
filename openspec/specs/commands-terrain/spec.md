# commands-terrain Specification

## Purpose

和地形有关的原版命令：找群系、找兴趣点、放一个地物、改一片的群系，以及改过的群系怎么存、影响什么。找结构和放结构在 `vanilla-structures`。

## Requirements

### Requirement: 找群系的命令

`/locate biome <群系或 #标签>`（权限 2 级）SHALL 照原版 26.3 从执行位置起找最近的群系：水平半径 6400 格、每 32 格一点，竖直每 64 格一点，按原版螺旋的先后取第一个。找到时回 `commands.locate.biome.success`，返回含 y 的距离（取整）；标签的名字后面带上找到的是哪个群系。找不到报 `commands.locate.biome.not_found`；没有这个群系报 `argument.resource.not_found`，没有这个标签报 `argument.resource_tag.not_found`。

#### Scenario: 找到最近的群系

- **WHEN** 种子 12345 的原版世界里在 (0, 64, 0) 执行 `/locate biome minecraft:desert`
- **THEN** 回的位置和照原版次序一个点一个点查出来的相同，返回值是到那里的三维距离取整

#### Scenario: 用标签找

- **WHEN** 执行 `/locate biome #minecraft:is_ocean`
- **THEN** 回话里的名字是 `#minecraft:is_ocean (<找到的群系>)`，那个群系在标签里

#### Scenario: 找不到

- **WHEN** 执行 `/locate biome minecraft:the_void`
- **THEN** 报 `commands.locate.biome.not_found`

#### Scenario: 没有这个群系

- **WHEN** 执行 `/locate biome minecraft:nope` 和 `/locate biome #minecraft:nope`
- **THEN** 分别报 `argument.resource.not_found` 和 `argument.resource_tag.not_found`

### Requirement: 找兴趣点的命令

`/locate poi <兴趣点或 #标签>`（权限 2 级）SHALL 在半径 256 格（三维距离）里已加载的区块中找最近的兴趣点。兴趣点的种类和对应的方块 SHALL 和原版 `PoiTypes` 相同（21 种，床只算床头），标签和原版 jar 里的三个相同。找到时回 `commands.locate.poi.success`，返回水平距离取整；找不到报 `commands.locate.poi.not_found`；没有这种兴趣点报 `argument.resource.not_found`，没有这个标签报 `argument.resource_tag.not_found`。

#### Scenario: 找到最近的

- **WHEN** 附近放了两个蜂箱，一远一近，执行 `/locate poi minecraft:beehive`
- **THEN** 回的是近的那个的位置，y 显示成 `~`

#### Scenario: 床只算床头

- **WHEN** 附近只有一张床，执行 `/locate poi minecraft:home`
- **THEN** 回的是床头那一格

#### Scenario: 用标签找

- **WHEN** 附近放了一个蜂箱，执行 `/locate poi #minecraft:bee_home`
- **THEN** 找到它，名字带上 `minecraft:beehive`

#### Scenario: 太远的不算

- **WHEN** 唯一的蜂箱在 300 格外
- **THEN** 报 `commands.locate.poi.not_found`

### Requirement: 放地物的命令

`/place feature <地物> [<位置>]`（权限 2 级）SHALL 在指定位置（没写时是执行位置）放一个原版地物，方块写进世界，回 `commands.place.feature.success`，返回 1。周围 3×3 个区块有没加载的报 `argument.pos.unloaded`；放不成报 `commands.place.feature.failed`；没有这个地物报 `argument.resource_or_id.no_such_element`。引擎没有的方块 SHALL NOT 放。

#### Scenario: 放一棵树

- **WHEN** 在草地上执行 `/place feature minecraft:oak`
- **THEN** 那里长出橡木原木和橡树叶，返回 1

#### Scenario: 放不成

- **WHEN** 在头顶两格就是石头的地方执行 `/place feature minecraft:oak`
- **THEN** 报 `commands.place.feature.failed`，世界没有变（原版在半空中种得成，只看头顶够不够高）

#### Scenario: 旁边没加载

- **WHEN** 位置所在的区块加载着，旁边一个没加载
- **THEN** 报 `argument.pos.unloaded`

#### Scenario: 没有这个地物

- **WHEN** 执行 `/place feature minecraft:nope`
- **THEN** 报 `argument.resource_or_id.no_such_element`

### Requirement: 改群系的命令

`/fillbiome <from> <to> <群系> [replace <群系或 #标签>]`（权限 2 级）SHALL 把两个角（先各自对齐到 4 格）之间的群系改成给的那个，写了 `replace` 时只改符合的；回 `commands.fillbiome.success.count`，返回真的变了的四分之一格数。体积超过 32768 格报 `commands.fillbiome.toobig`；有区块没加载报 `argument.pos.unloaded`；一格都没变报 `commands.fillbiome.no_changes`。

#### Scenario: 改一片

- **WHEN** 在平原上对 16×16×16 格执行 `/fillbiome … minecraft:desert`
- **THEN** 返回 64，那一片中间的 `execute if biome` 认 `minecraft:desert`，外面的不变

#### Scenario: 只改符合的

- **WHEN** 一片里一半是沙漠、一半是平原，执行 `/fillbiome … minecraft:forest replace minecraft:desert`
- **THEN** 只有沙漠那一半变成森林，返回那一半的四分之一格数

#### Scenario: 没有变化

- **WHEN** 同一条 `/fillbiome` 再执行一次
- **THEN** 报 `commands.fillbiome.no_changes`

#### Scenario: 太大

- **WHEN** 两个角是 (0, 0, 0) 和 (63, 63, 63)
- **THEN** 报 `commands.fillbiome.toobig`，带上 32768 和 226981（对齐到 4 格以后是 0～60，每边 61 格）

#### Scenario: 没加载

- **WHEN** 范围碰到没加载的区块
- **THEN** 报 `argument.pos.unloaded`，一格都没改

### Requirement: 改过的群系影响气候和颜色

地表的群系被改过的地方，气温、下雨还是下雪、按群系刷的生物和草木水的颜色 SHALL 照改过的群系来。改群系 SHALL NOT 改变已经有的方块，也 SHALL NOT 改变以后生成的区块。

#### Scenario: 气候跟着变

- **WHEN** 把平原地表的一片改成 `minecraft:snowy_plains`
- **THEN** 那里的气候冷得能下雪，旁边没改的不变

#### Scenario: 生成不受影响

- **WHEN** 改过群系以后再生成同一列和相邻的列
- **THEN** 方块和没改时逐格相同

### Requirement: 改过的群系存进世界

改过的群系 SHALL 随世界存盘，再打开时还在。没改过群系的世界 SHALL NOT 多出文件。文件坏了 SHALL 写一条警告、当作没改过，世界照样能开。

#### Scenario: 存了再读

- **WHEN** 改过群系，存盘，再打开
- **THEN** 改过的地方还是改过的群系，没改的地方和原来一样

#### Scenario: 没改过不写文件

- **WHEN** 没用过 `/fillbiome` 的世界存盘
- **THEN** 世界目录里没有 `biomes.json`

#### Scenario: 文件坏了

- **WHEN** `biomes.json` 和它的备份都不是能认的内容
- **THEN** 写一条警告，世界能打开，群系照种子算

### Requirement: 地形命令的视图

客户端 SHALL 有视图 `commands:terrain`：进原版世界，用命令放一棵树、一个镜像的模板、改一片群系，检查方块和群系都到位，截图。

#### Scenario: 视图通过

- **WHEN** 跑 `client.exe --preset 上次 --ui-test commands:terrain`
- **THEN** 退出码 0，截图里看得见放下的树和颜色变了的草地
