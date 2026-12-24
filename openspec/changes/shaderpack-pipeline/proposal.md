# 光影包接进渲染

## Why

`shaderpack-core` 只会读光影包、把着色器翻译成 SPIR-V，画面上还看不到。用户要的是：在游戏里选一个光影包，画面就是这个包画出来的。

## What Changes

- 选了光影包以后，世界的画面整个由光影包画：阴影、天空、地形、水、实体、手、粒子、天气，再加全屏的 `deferred`、`composite`、`final`。阶段顺序、渲染目标、回退链照 Vulkan 版 Iris。
- 包放 `run/shaderpacks/`（文件夹或 zip）；设置面板里能选、能关，不用重启；命令行 `--shaderpack <名字>`。
- 翻译和建管线在后台做，没好之前用内置的画法；某个程序用不了时照回退链走，日志写清楚，不崩。
- 带几何着色器的程序用运行时从本机官方库加载的 `shaderc` 编；另有一个全部用它编的调试开关。
- 没选光影包时，画面、帧时间、显存和内存都不变。

不做：选项界面、曲面细分、SSBO、LabPBR 贴图、`RealtimeSettings`，不改内置光影。

## Capabilities

### New Capabilities

- `shaderpack-pipeline`: 在游戏里选光影包，并用它画世界。

### Modified Capabilities

无。

## Impact

- `crates/shaderpack`：加阶段和目标的规划（纯计算）、地形自己取顶点数据的翻译变体、几何着色器、`shaderc` 的加载。
- `crates/gfx`：新目录 `src/pack/`，`lib.rs` 的一帧里加一条分支；`terrain.rs` 给每个面加可选的方块编号。
- `crates/world`：网格化加一个开关，打开时近处的面不合并、带方块编号。
- `crates/client`：选包、uniform 的值、编号对应、视图 `shaderpack:*`。
- `gfx` 依赖 `shaderpack`；不加新的外部依赖，除非加载 `shaderc.dll` 要用到。
