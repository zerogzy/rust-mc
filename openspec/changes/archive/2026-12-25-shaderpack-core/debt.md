# 没做的和以后要注意的：shaderpack-core

## 翻译不了的

- 几何着色器：naga 没有这个阶段，纯 Rust 的路必然翻不了。iterationT 有 4 个程序带它（根、`world1`、`world-1` 的 `gbuffers_terrain`，根的 `gbuffers_skytextured`）。规划会话 2026-12-25 定（用户可以改）：下一步 `shaderpack-pipeline` 里，带几何着色器的程序用运行时从本机官方库加载的 `shaderc` 编，量过的数字见 `bench.md`；几何阶段的改写还没有写。
- 计算着色器、曲面细分、自定义图像、SSBO：范围外。程序同时有 `.csh` 和 `.fsh` 时只翻光栅那部分，不报不支持。Derivative 有 3 个只有 `.csh` 的程序（三个维度的 `deferred4`）。
- `frexp`、`textureQueryLod`、`textureQueryLevels`、`interpolateAt*`、进位乘加：报不支持，两个试点包没有用到。

## 没做

- Iris 的 `RealtimeSettings`（不重新加载就能改的选项）。
- 核心模式名字：`vaPosition`、`projectionMatrix` 等不声明也认，是照 Iris 按名字替换；别的没声明的名字报错。
- 试点包的更新版本：两个包的本机文件里没写版本号，网上只找到说法不一的转载站，没有能确认的作者发布页，没有下。要用户给来源。

## 有意和 Iris 不同的

- 一个程序的 include 出错只坏这一个程序，Iris 整个包读不进。
- 矩阵由引擎直接给 OpenGL 式的，着色器里不还原（design.md D5）。
- 函数调用、全局量的初值、结构体成员最多套 256 层，括号 256 层，语句和表达式跨函数累计 8000 层，宏展开 400 万个记号；超过报错。

## 接进渲染时要注意的

- 建管线：`frontFace` 用 `CLOCKWISE`，视口高度为正；深度照清单的 `depth`：`Reversed` 是大于等于、清 0，`Forward`（阴影）是小于、清 1。
- 中间画面第 0 行是 OpenGL 的最下面一行，贴到屏幕时翻一次。
- 变换块和 `gbufferProjection` 这些 uniform 都要给 OpenGL 式的矩阵（正向、-1～1）。
- 没有扩展宏（`MC_GL_EXT_*`），设备支持什么要在建 `Env` 时加进去。
- 换包、改选项、换显卡信息（`Env`）都会换缓存的文件，旧文件没有人清。
- 清单里采样器的名字是包里的原名；`gtexture` 是正在画的贴图，`iris_centerDepthSmooth` 是引擎要自己准备的 1×1 贴图。
