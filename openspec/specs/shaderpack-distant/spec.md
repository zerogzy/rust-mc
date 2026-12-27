# shaderpack-distant Specification

## Purpose

选了光影包时视距外的远景怎么画：用包的 `dh_*` 程序、给包的数据和深度、和近处的交界、阴影里的远景，以及光影包的计算着色器；没选包时一切照旧。

## Requirements

### Requirement: 远景由光影包画

选了带 `dh_terrain` 的光影包、远景开着时，视距以外的地形 SHALL 用包的 `dh_terrain` 画，水 SHALL 用 `dh_water` 画，包里没有 `dh_water` 时用 `dh_terrain`。远景 SHALL 在近处的地形之前画，水在 `deferred` 之后画。包没有 `dh_terrain` 时 SHALL 不画远景，不报错。

#### Scenario: 远景是包画的

- **WHEN** 选一个把 `dh_terrain` 涂成固定颜色的包，站在高处看远处的地面
- **THEN** 视距外的地面是这个颜色，视距内的不是

#### Scenario: 远处的水

- **WHEN** 包的 `dh_water` 和 `dh_terrain` 输出不同的颜色，画面里有视距外的水面
- **THEN** 水面是 `dh_water` 的颜色

#### Scenario: 没有远景程序的包

- **WHEN** 选一个没有 `dh_*` 的包
- **THEN** 规划里没有远景，视距外是包画的天空

### Requirement: 远景给包的数据

远景的顶点 SHALL 给出相对相机的位置、颜色（贴图的平均色乘当地的色调）、法线、光照和 `dhMaterialId`，材质编号照 Iris 的 `DH_BLOCK_*`。`dhRenderDistance`、`dhFarPlane`、`dhProjection` SHALL 照 Iris 的公式算。远景开着时 SHALL 定义 `DISTANT_HORIZONS`，关着时不定义。

#### Scenario: 材质编号

- **WHEN** 查草方块、树叶、石头、沙子、雪、水、岩浆、原木的材质编号
- **THEN** 依次是 `DH_BLOCK_GRASS`、`LEAVES`、`STONE`、`SAND`、`SNOW`、`WATER`、`LAVA`、`WOOD` 的值

#### Scenario: 远平面

- **WHEN** 远景画到 4000 格
- **THEN** `dhRenderDistance` 是 4000，`dhFarPlane` 是 4512×√2，`dhProjection` 把这个距离映射到深度 1

#### Scenario: 关掉远景

- **WHEN** 远景设成关，加载一个用 `#ifdef DISTANT_HORIZONS` 分支的包
- **THEN** 走的是没有定义的那一支

### Requirement: 远景的深度

包 SHALL 能从 `dhDepthTex0`（同 `dhDepthTex`）读到远景的深度，从 `dhDepthTex1` 读到画水之前的；没有远景的像素是 1。包没有 `dh_terrain` 时这几个名字 SHALL 给主画面的深度。用 `texelFetch` 读近处或远景的深度、位置在画面外时 SHALL 得到 0，和 OpenGL 下一样。

#### Scenario: 读到画外

- **WHEN** 包用 `texelFetch` 读深度，位置在画面里、左边外、右边外、上边外各一次
- **THEN** 画面里的是换算过的深度，其余三个是 0

#### Scenario: 用深度还原位置

- **WHEN** 包在 `composite` 里用 `dhDepthTex0` 和 `dhProjectionInverse` 还原远景的位置
- **THEN** 还原出的距离在视距和远景距离之间

### Requirement: 近处和远景接得上

近处的地形和远景之间、远景相邻两级之间 MUST NOT 露出天空的缝，也 MUST NOT 有两层轮流显示。

#### Scenario: 没有缝

- **WHEN** 选测试包，站在高处看一片平地，画面里有近处、远景和它们的交界
- **THEN** 地平线以下没有一个像素是天空的颜色

### Requirement: 阴影里的远景

包写了 `dhShadow.enabled=true` 并且有 `dh_shadow` 时，阴影图里 SHALL 有远景；没写或者是 `false` 时没有。

#### Scenario: 开关

- **WHEN** 同一个包分别写 `dhShadow.enabled=true` 和 `false`
- **THEN** 规划里前一个画远景的阴影，后一个不画

### Requirement: 没选光影包时不变

没选光影包时，远景的画法、绘制命令和显存 MUST 和以前一样。

#### Scenario: 对照

- **WHEN** 不选包拍 16 个展示视图
- **THEN** 和改之前的画面一致

### Requirement: 计算着色器照 Iris

包的计算着色器 SHALL 在同名的全屏程序之前跑，没后缀的在前，再按 `_a` 到 `_z`；组数照 `workGroups`、`workGroupsRender` 算；`colorimgN`、`shadowcolorimgN` SHALL 绑定正在读的那一张。有一个翻译不过、建不了的，这个包 SHALL 用不了：画面回到内置的画法，日志写是哪一个、为什么。

#### Scenario: 先后和组数

- **WHEN** `deferred2` 有 `.csh`、`_a.csh` 和片元着色器，组的大小是 8×8，`workGroupsRender` 是 0.5、0.5，画面 1601×900
- **THEN** 依次跑两个计算、一个全屏，每个计算是 101×57 组

#### Scenario: 写进去的读得到

- **WHEN** 测试包的计算着色器往 `colorimg` 里写一个颜色，后面的 `composite` 读同一个目标
- **THEN** 画面上是这个颜色

#### Scenario: Derivative 的 deferred4

- **WHEN** 加载 Derivative 的默认预设
- **THEN** `deferred4` 翻译成功，规划里有它，日志里没有跳过它

#### Scenario: 有一个编不过

- **WHEN** 包里一个计算着色器语法有错，别的程序都对
- **THEN** 包报错，写着这个计算着色器的名字和出错的位置；画面是内置的画法

### Requirement: 自定义图像和缓冲留到下一帧

`image.*` 的图像 SHALL 所有程序共用一份，写进去的后面的程序读得到。写了要清的 SHALL 每帧开头清成 0，不清的内容 SHALL 留到下一帧；`bufferObject.*` 一开始是 0，内容留到下一帧。相对尺寸的在窗口变了以后 SHALL 按新的画面重建。

#### Scenario: 体素图

- **WHEN** 测试包画阴影时把一种方块的位置写进三维图像，`shadowcomp` 按它往另一张写颜色，`final` 采样后一张
- **THEN** 画面上那种方块附近是写进去的颜色，拿走方块以后颜色没了

#### Scenario: 留到下一帧

- **WHEN** 计算着色器每帧把一张不清的图像和一个缓冲里的数各加一，另一张要清的也加一
- **THEN** 第 10 帧前两个是 10，要清的是 1
