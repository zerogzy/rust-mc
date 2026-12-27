# earth-mod Specification

## Purpose

真实地球地形是模组 `real_earth`：登记自己的预设、新建世界的选项和地图的数据来源；老世界一直打得开，没装它时底层照常用。

## Requirements

### Requirement: 真实地球是模组

模组 `real_earth` SHALL 登记生成器和预设 `real_earth:earth`，老名字 `rmc:earth` SHALL 是它们的别名。它 SHALL 在游戏的模组列表里，默认不装，`--mods` 里写上才装。生成的每一格 SHALL 和搬家之前一样。

#### Scenario: 登记的预设

- **WHEN** 只装 `real_earth`，列出世界预设
- **THEN** 依次是 `minecraft:normal`、`minecraft:flat`、`real_earth:earth`；按 `rmc:earth` 查得到 `real_earth:earth`

#### Scenario: 逐方块不变

- **WHEN** 用平地代替地球数据，分别生成（地面 y = 200、石头、`Cfb`，地底全放出来）和（地面 y = 90、草方块、`ET`，地底不放）的区块 (0, 0) 和 (−3, 7)
- **THEN** 逐方块的哈希是 `0x76363eee869d21ea` 和 `0xda892e9709c1700f`

#### Scenario: 默认不装

- **WHEN** 不带 `--mods` 启动，列出世界预设
- **THEN** 只有 `minecraft:normal` 和 `minecraft:flat`

### Requirement: 底层不依赖真实地球

`crates/` 下除了模组名单 `modlist`，SHALL 没有一个 crate 的普通依赖里有 `real_earth`。

#### Scenario: 依赖里没有

- **WHEN** 查 `crates/` 下每个 crate 的 `Cargo.toml` 的 `[dependencies]`、`[build-dependencies]` 和按平台分的依赖
- **THEN** 只有 `modlist` 写了 `real_earth`，没有一个写 `earth`

#### Scenario: 不装也能玩

- **WHEN** 用 `--mods` 去掉 `real_earth` 启动，打开新建世界界面，直接创建
- **THEN** 建出来的是 `minecraft:normal`，地图类型只在它和超平坦之间轮换

### Requirement: 老世界

存档里写着 `earth-2`（或 `earth-1`）和经纬度的世界 SHALL 照常打开，再存 SHALL 写成 `earth-2` 加经纬度，不写 `generator`。没装 `real_earth` 时 SHALL 打不开，提示里写明缺的模组，存档文件 SHALL 一个字节都不变。

#### Scenario: 打开再存

- **WHEN** 装着 `real_earth`，打开 `earth-2`、纬度 46.5、经度 8.0、比例尺 5 的存档，保存关闭
- **THEN** 地形的预设是 `real_earth:earth`，设置里是这三个数，改过的方块都在；`world.json` 里 `terrain` 还是 `earth-2`，`earth` 不变，没有 `generator`

#### Scenario: 没装模组

- **WHEN** 没装 `real_earth`，打开同一个存档
- **THEN** 打不开，报错里有 `real_earth`；存档目录里的文件和内容都不变；世界列表里这个世界标成打不开，说明里有 `real_earth`

### Requirement: 新建世界的选项

模组 SHALL 能给世界预设登记新建世界时的选项（照 NeoForge `RegisterPresetEditorsEvent`、26.3 `PresetEditor`）。真实地球的选项 SHALL 和搬家之前一样：出生点按钮轮换 19 个地点，也能自己填经纬度；纬度不在 −80 到 80、经度不在 −180 到 180 时不能创建。

#### Scenario: 选地点

- **WHEN** 选真实地球，按一次出生点，创建
- **THEN** 新世界的预设是 `real_earth:earth`，设置是纬度 27.96、经度 86.83、比例尺 5

#### Scenario: 填错

- **WHEN** 选真实地球，纬度填 `95`，创建
- **THEN** 没有创建，停在"世界"页，页面上有"纬度填 -80 到 80，经度填 -180 到 180。"

#### Scenario: 没有选项的预设

- **WHEN** 选 `minecraft:normal`
- **THEN** "自定义"按钮是灰的，有填种子的框

#### Scenario: 重新创建

- **WHEN** 在世界列表里对纬度 46.5、经度 8.0 的真实地球世界按"重新创建"
- **THEN** 选中的是真实地球，纬度框是 `46.5`，经度框是 `8`

### Requirement: 地图的数据来源

模组 SHALL 能给生成器登记地图的数据来源：世界的边界、经纬度、比例尺、底图、地名、数据出处。没有登记的世界，地图 SHALL 没有边界、不显示经纬度和地名。

#### Scenario: 经纬度

- **WHEN** 取真实地球（纬度 31.04、经度 109.57、比例尺 5）的数据来源，把方块坐标 (0, 0)、(12345, −67890) 换成经纬度再换回来
- **THEN** (0, 0) 是北纬 31.04、东经 109.57，误差小于 0.000001 度；换回来的坐标误差小于 0.01 格

#### Scenario: 找地名

- **WHEN** 在真实地球的地图里搜"北京"，在 `minecraft:normal` 的地图里也搜"北京"
- **THEN** 前者第一个结果是地名北京，后者没有结果

#### Scenario: 出处

- **WHEN** 打开两种世界的地图设置
- **THEN** 真实地球的底下写着 Mapterhorn、ESA WorldCover、AWS Terrain Tiles、Natural Earth，`minecraft:normal` 的没有

### Requirement: 矿跟着模组走

按离地面多深放矿的那张表和放法 SHALL 在 `real_earth` 里，底层没有。真实地球里每一格矿 SHALL 和搬之前一样；模组 SHALL 照旧能按原版的放置名（`neoforge:remove_features`）去掉它们。

#### Scenario: 搬之前之后一样

- **WHEN** 没有地物表，用固定的种子和地面高度放 64 列的矿
- **THEN** 结果的哈希等于搬之前的代码算出的值

#### Scenario: 去掉煤矿

- **WHEN** 修改器从 `#minecraft:is_overworld` 删 `minecraft:ore_coal_lower` 和 `minecraft:ore_coal_upper`，在真实地球的平地替身上生成
- **THEN** 没有 `coal_ore`，别的矿还在
