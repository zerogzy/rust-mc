# resource-packs Specification

## Purpose

资源包照原版来：认 `run\resourcepacks\` 里的哪些、几个包怎么叠、在界面里怎么选、怎么不重开就换上；底层自己不带替换原版的贴图。

## Requirements

### Requirement: 底层只用官方的外观

没选资源包时，原版方块和物品的贴图、模型、方块状态、颜色图 SHALL 和官方 26.3 jar 里的一样。程序里 SHALL NOT 编进第三方材质包的文件。贴图的透明度 SHALL NOT 当成发光的记号。

#### Scenario: 一个包也不选

- **WHEN** 不选资源包，读铁矿石、铁锭、蒲公英的模型和贴图，以及草的颜色图
- **THEN** 每个文件的内容和官方 jar 里的逐字节相同

#### Scenario: 透明度 252 的像素照常受光

- **WHEN** 掉在地上的物品贴图里有透明度 252、253、200 的像素
- **THEN** 它们的光照和透明度 255 的像素一样算

### Requirement: 认资源包

`run\resourcepacks\` 里带 `pack.mcmeta` 的文件夹和 zip SHALL 列为资源包，编号 `file/<文件名>`。`pack.mcmeta` 读不出来的 SHALL 不列、打一条带文件名的警告。声明的格式范围不含 97.1 的 SHALL 照原版 `PackCompatibility` 分成旧、新两种不兼容；格式字段不合原版 `PackFormat` 的校验、说明还读得出来的是「未知」。这三种仍能选。

#### Scenario: 文件夹里的几种东西

- **WHEN** 文件夹里有一个好的 zip、一个好的文件夹包、一个没有 `pack.mcmeta` 的 zip、一个 `pack.mcmeta` 不是 JSON 的 zip、一个文本文件
- **THEN** 列出前两个；第四个有一条警告，写着它的文件名

#### Scenario: 格式范围

- **WHEN** 五个包分别写：`pack_format` 46；`pack_format` 46、`supported_formats` [46, 128]、`min_format` 46、`max_format` 128；`min_format`、`max_format` 都是 97；`min_format`、`max_format` 都是 98；只有 `pack_format` 97
- **THEN** 依次是旧、兼容、兼容、新、未知

### Requirement: 叠放的先后

选中的资源包 SHALL 盖住模组和官方的同名文件，列表里靠上的盖住靠下的；一个包没有的文件往下找。`overlays` 里范围包含 97.1 的条目 SHALL 盖住这个包的根目录，写在后面的盖住前面的。语言文件（官方的和各模组的）SHALL 逐条合并，不是整份替换。包里的 `sounds.json`、`font/`、`atlases/`、`shaders/`、`post_effect/` 这一版不读，照旧用官方的。贴图的 `.mcmeta` SHALL 只认和贴图同一层或更靠上的层里的。

#### Scenario: 换掉有动画的贴图

- **WHEN** 包里有 `block/water_still.png`、没有它的 `.mcmeta`；另一个包只有语言文件，里面只有一条「泥土」的名字
- **THEN** 水的静止贴图没有动画；泥土用新名字，石头还是原来的名字

#### Scenario: 两个包有同一张贴图

- **WHEN** 甲、乙两个包都有 `block/dirt.png`，乙还有 `block/stone.png`，选中的次序从上到下是甲、乙
- **THEN** 泥土用甲的，石头用乙的，沙子用官方的；把乙移到最上面以后泥土用乙的

#### Scenario: 叠加层

- **WHEN** 包的 `overlays` 有三条，范围是 46 到 55、76 到 128、90 到 128，三个目录和根目录各有一张不同的 `block/dirt.png`
- **THEN** 用第三条的

### Requirement: 选择界面

设置里的"资源包" SHALL 打开照原版 `PackSelectionScreen` 的界面：左列没选的，右列选中的，靠上的优先；点图标选中、取消、上移、下移。新选中的 SHALL 插在最上面。"默认" SHALL 一直在右列、不能取消。选不兼容的包前 SHALL 先问一句。搜索按编号、标题、说明筛。

#### Scenario: 选中、移动、取消

- **WHEN** 依次点甲、乙的"选中"，点乙的"下移"，再点甲的"取消"
- **THEN** 右列依次是「甲、默认」「乙、甲、默认」「甲、乙、默认」「乙、默认」，左列里又有了甲

#### Scenario: 选不兼容的包

- **WHEN** 点一个旧格式的包，在确认界面点"否"，再点一次、点"是"
- **THEN** 第一次没选上，第二次选上了

### Requirement: 当场换上

点"完成"时选中的包和原来不同，游戏 SHALL 不重启就换上：方块、物品、界面图标、粒子和小地图都用新的。没变时 SHALL 不重新装载。换不成时 SHALL 打警告，退回一个包也不选。

#### Scenario: 开着世界换包再换回来

- **WHEN** 世界里选上一个把泥土换成纯红色的包，点"完成"；再取消它，点"完成"
- **THEN** 第一次以后泥土方块和它的图标是红的，第二次以后和没换过时一样

#### Scenario: 什么也没改

- **WHEN** 打开界面，选中一个包又取消，点"完成"
- **THEN** 不重新装载

### Requirement: 记住选了哪些

选中的包和先后 SHALL 存进设置，下次启动时用上。设置里有、文件夹里已经没有的 SHALL 去掉并打警告，别的照用。没有这一项的旧设置 SHALL 当成一个也没选。

#### Scenario: 重开以后还在

- **WHEN** 选中甲、乙存下，删掉甲的文件，再读设置
- **THEN** 选中的只有乙，有一条警告写着甲

### Requirement: 半透明层的门槛

半透明层里透明度低于 0.1 的像素 SHALL 丢掉，不写颜色、法线和深度；0.1 以上的 SHALL 照画（原版半透明层的门槛）。

#### Scenario: 门槛两侧

- **WHEN** 半透明的面上有透明度 25/255 和 26/255 的像素
- **THEN** 前者丢掉，后者画出来
