# Proposal

## Why

用户 2026-12-25 定了要支持光影包（`docs/总纲/计划.md` 原则第一条）。光影包是一堆 OpenGL 的 GLSL 源码加几个 properties 文件，约定由 OptiFine 和 Iris 定，引擎现在一样都不认，而且渲染用的是 Vulkan。最没把握的是"现成光影包的着色器能不能在不带 C++ 编译器的前提下变成 SPIR-V"，这一步先把它做出来、在两个真实的包上量清楚，再谈接进渲染管线。

## What Changes

- 新 crate `crates/shaderpack`，不依赖 `gfx`、`world`、`client`，现有行为一个都不变。
- 读光影包（文件夹和 zip）：程序清单、维度目录、`#include`、语言文件、选项和预设、`shaders.properties`、三个编号表、源码里的约定常量和注释。规则照最新的 Vulkan 版 Iris（26.4 分支，commit `82c5f0ad`）。
- 自定义 uniform 和 `variable` 的表达式能求值。
- 照 Iris 的 Vulkan 路径把每个光栅程序改写成 Vulkan 的 GLSL，再编成 SPIR-V，附一份清单：uniform 块的布局、采样器、顶点输入、渲染目标。工具链全是 Rust：自己写的预处理器和 GLSL 改写器，加仓库里已经在用的 naga。
- 量一量另一条路：运行时从本机官方文件里加载原版自带的 shaderc（Iris 用的就是它），只记数字和代价，不加进来。
- 标准 uniform 的名字表，标明引擎现在给得出还是给不出。
- 翻译结果按"包的内容加选项"缓存到磁盘。
- 在 Derivative 和 iterationT 上实测，逐个程序记结果和耗时。

不做：接进渲染管线、界面；计算着色器、几何和细分着色器、自定义图像、SSBO（读得进，标成不支持）；LabPBR 贴图；内置光影不动。

## Capabilities

### New Capabilities

- `shaderpack-loader`：读光影包，得到结构化的程序、选项、指令、编号表、自定义 uniform。
- `shaderpack-glsl`：把光影包的 GLSL 翻译成 SPIR-V 和清单，带缓存；标准 uniform 名字表。

### Modified Capabilities

（没有。）

## Impact

- 新增 `crates/shaderpack`；根 `Cargo.toml` 的 `crates/*` 已经包含新 crate，`Cargo.lock` 多一个包和 naga 的 `glsl-in` 特性带来的 `pp-rs`。
- `tools/ci/test.ps1` 的本机清单加一个读试点包的测试文件。
- `README.md` 的 crate 表和 `docs/总纲/计划.md` 的「进度」各加一行。
