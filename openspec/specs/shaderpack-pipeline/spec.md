# shaderpack-pipeline Specification

## Purpose

选一个 OptiFine、Iris 格式的光影包，世界就由这个包画：选包和换包、阶段和渲染目标、各类几何体用哪个程序、顶点数据和 uniform、几何着色器用的官方 shaderc，以及没选包时一切照旧。

## Requirements

### Requirement: 选光影包

游戏 SHALL 从 `run/shaderpacks/` 列出光影包（带 `shaders` 目录的文件夹和 zip），在设置里能选、能关，换包不用重启，选择记在设置里。命令行 `--shaderpack <名字>` 只管这一次运行，不改设置。

#### Scenario: 列出包

- **WHEN** 目录里有一个光影包文件夹、一个光影包 zip 和一个不是光影包的文件夹
- **THEN** 列表里只有前两个，按名字排序

#### Scenario: 命令行选的包不存在

- **WHEN** 用 `--shaderpack` 给出目录里没有的名字
- **THEN** 日志写明找不到哪个包，画面用内置的画法，设置不变

### Requirement: 没选光影包时一切照旧

没选光影包时，游戏 MUST NOT 为光影包分配显存、改变网格数据或多跑绘制，画面和加这个功能以前一样。

#### Scenario: 网格数据不变

- **WHEN** 没选光影包时网格化一个区段
- **THEN** 出的面和以前逐个相同

### Requirement: 阶段和渲染目标

一帧 SHALL 照 Iris 的顺序执行：`shadow`、`shadowcomp`、`prepare`、不透明的几何体、`deferred`、半透明的几何体、`composite`、`final`；包里没有的跳过。`colortexN` 的格式、清除、尺寸、来回交换和 mipmap SHALL 照包里的约定；没写约定的用 Iris 的默认值。

#### Scenario: 全屏阶段来回交换

- **WHEN** 两个相邻的全屏程序都读写同一个 `colortexN`
- **THEN** 每个程序读到的是上一个程序写的那一张，写的是另一张

#### Scenario: 不清除的目标留到下一帧

- **WHEN** 包声明某个 `colortexN` 不清除
- **THEN** 下一帧第一个读它的程序读到上一帧最后写的内容

#### Scenario: 一个程序写尺寸不同的目标

- **WHEN** 一个全屏程序要写的几个目标尺寸不一样
- **THEN** 这个包报错并写明程序和目标，画面用内置的画法

### Requirement: 几何体走各自的程序

地形、水、实体、方块实体、手、粒子、天气、天空、选中框的线和破坏裂纹 SHALL 各用自己的 `gbuffers_*` 程序；包里没有或者用不了的，照 Iris 的回退链找下一个。阴影用 `shadow` 那一组。引擎自己的远景用近处地形的程序：不给包定义 `DISTANT_HORIZONS`，`dh_*` 不用，和没装 Distant Horizons 的 Iris 一样。引擎没有云的几何体，`gbuffers_clouds` 不画。半透明的实体、粒子在 `deferred` 之前还是之后画 SHALL 照包里的 `separateEntityDraws`、`particles.ordering`、`particles.before.deferred`；选中框和破坏裂纹在 `deferred` 之前画。

#### Scenario: 粒子的先后照包的声明

- **WHEN** 包有 `deferred`，写着 `particles.before.deferred = true`
- **THEN** 粒子在 `deferred` 之前画；去掉这一行，粒子改到 `deferred` 之后

#### Scenario: 程序缺了走回退链

- **WHEN** 包里只有 `gbuffers_textured`，没有 `gbuffers_terrain`、`gbuffers_water`
- **THEN** 地形和水都用 `gbuffers_textured`

#### Scenario: 程序翻不过也走回退链

- **WHEN** `gbuffers_terrain` 翻译失败，`gbuffers_textured_lit` 可用
- **THEN** 地形用 `gbuffers_textured_lit`，日志写明哪个程序、什么原因

### Requirement: 地形的顶点数据

地形 SHALL 给光影包原版那一套顶点数据：位置、颜色（带环境光遮蔽）、图集里的贴图坐标、0～240 的光照、法线、方块编号、贴图块的中心、切线。每个面只盖一格，贴图坐标落在图集里它自己那一块。

#### Scenario: 大面拆成一格一格

- **WHEN** 选了光影包，网格化一片 16×16 的同种方块
- **THEN** 朝上的面有 256 个，每个只盖一格，用的都是这种方块的材质

#### Scenario: 方块编号照 block.properties

- **WHEN** `block.properties` 写着 `block.10001=grass_block`
- **THEN** 草方块的 `mc_Entity.x` 是 10001，没写到的方块是 -1

### Requirement: 标准 uniform 的值

引擎给得出的标准 uniform SHALL 每帧填上实际的值，含义和坐标约定照 Iris；给不出的填 Iris 在没有这个信息时的值。自定义 uniform 每帧求值。

#### Scenario: 太阳的位置

- **WHEN** 世界时间是正午，`sunPathRotation` 是 0
- **THEN** `sunPosition` 转回世界方向朝正上方，长度是 100，`shadowLightPosition` 和它相同

#### Scenario: 上一帧的矩阵

- **WHEN** 相机在两帧之间动了
- **THEN** 第二帧的 `gbufferPreviousModelView`、`previousCameraPosition` 等于第一帧的 `gbufferModelView`、`cameraPosition`

### Requirement: 编译不卡住画面

换包和改选项时，翻译和建管线 SHALL 在后台做，做完之前画面用原来的画法。整个包用不了时 SHALL 用内置的画法并在日志写明原因，游戏不崩。

#### Scenario: 坏包

- **WHEN** 选了一个 `final` 有语法错误的包
- **THEN** 游戏继续用内置的画法，日志写明是 `final` 和错误的内容

### Requirement: 官方 shaderc

带几何着色器的程序 SHALL 用从本机官方库加载的 `shaderc` 编；加载前核对官方版本文件里的 SHA-1，对不上 MUST NOT 加载。本机没有官方库时，这些程序算翻不过，走回退链。

#### Scenario: 哈希对不上

- **WHEN** 找到的 `shaderc` 库文件和版本文件里的 SHA-1 不一致
- **THEN** 不加载它，日志写明，带几何着色器的程序走回退链

### Requirement: 看得出是光影包画的

仓库 SHALL 自带一个小的测试光影包和对应的截图视图，每个阶段写认得出的颜色或图案，用像素断言检查。

#### Scenario: 测试包的画面

- **WHEN** 用测试光影包跑 `shaderpack:test` 视图
- **THEN** 截图里各阶段的色块在规定的位置、颜色在容差之内
