# Design

## Context

光影包的格式由 OptiFine 和 Iris 定，没有正式标准。对照的是最新的 Vulkan 版 Iris：IrisShaders/Iris 的 `26.4` 分支，commit `82c5f0ad25004af665a20058226500df035c232e`（2026-12-22，1.12.4，本机 `reference/Iris`）。它对应的游戏版本是 26.4，本项目是 26.3；同一作者的 `26.3-new` 分支（`a396565e`，1.12.3）和它的差别里，和本变更有关的只有 `particle.properties`（26.3-new 有，26.4 还没有，这里读）和实时设置。没有发现新的光影包格式：包仍然是 GLSL 的 gbuffers、composite、final 那一套，Vulkan 下只是多一个 `IRIS_VULKAN` 宏，`MC_GL_VERSION` 是 0，`MC_GLSL_VERSION` 是 450。

谁用什么把 GLSL 编成 SPIR-V：

- Iris：`vulkan/VulkanShaderCompiler.java`，用 LWJGL 的 `shaderc`（目标 Vulkan 1.2、SPIR-V 1.5、优化开到 performance），编完用 `spvc` 查接口占的分量数。
- 原版 26.3：官方库清单（`26.3.json`）带 `lwjgl-shaderc` 和 `lwjgl-spvc` 3.4.3 的原生库。

引擎现在的约定（`crates/gfx`）：主画面反向深度（清成 0，`GREATER_OR_EQUAL`），阴影图正向深度（`LESS`），视口高度是正的，WGSL 着色器由 naga 翻转 y。

## Goals / Non-Goals

**Goals:** 读得进、翻得过；结果确定、可缓存；坏包不崩；产物够下一步直接建管线。

**Non-Goals:** 接进 `gfx`；计算、几何、细分着色器；自定义图像、SSBO；LabPBR；选项界面；Iris 的实时设置（`RealtimeSettings`）；没有 `block.properties` 时的老编号表（`LegacyIdMap`）。

## Decisions

### D1 工具链：自己改写，naga 编

`预处理 → 解析成语法树 → 带类型的改写 → 规整过的 Vulkan GLSL 450 文本 → naga 的 GLSL 前端 → naga 校验 → SPIR-V 1.3`。

naga 31 仓库里已经在用，只多开 `glsl-in` 特性，不改构建环境。它的 GLSL 前端只吃 Vulkan 风格的核心写法，而且有缺口（写了 126 个小例子试，21 个不过，见 D6），所以前面要有一层带类型的改写。解析器自己写：现成的 `glsl-lang` 只有语法树、没有类型，不认兼容模式，拆采样器、补转换都要类型。

naga 没有几何着色器，所以带几何着色器的程序走这条路一定翻不过。中间产物是标准的 Vulkan GLSL，以后换成 shaderc 时改写层照用。

备选：运行时从本机官方文件加载 `shaderc.dll`（`libraries/org/lwjgl/lwjgl-shaderc/3.4.3/…-natives-windows.jar`，6.5 MB）。在仓库外试过，能加载，几何着色器编得过，不改本机和 CI 的构建环境。这一步不加进来：范围写明需要 shaderc 时停下来报告。实测数字和代价记在 `bench.md` 和收尾说明里，由用户定。

naga 对不支持的写法会 panic，调用处用 `catch_unwind` 包住，变成一条错误。

### D2 模块

`source`（文件夹、zip、内存）、`props`（Java properties）、`pp`（C 预处理器，GLSL 和 properties 共用）、`include`、`options`、`shader_props`、`directives`、`idmap`、`lang`、`expr`（自定义 uniform）、`uniforms`（标准表）、`env`（环境宏）、`pack`（总入口）、`glsl::{lex,ast,parse,types,lower,print}`、`translate`、`cache`。不依赖引擎别的 crate。

### D3 读包照 Iris，几处有意不同

- 照搬：选项的认法和改写（`OptionAnnotatedSource`）、预设匹配（`ProfileSet`）、维度目录整个代替根目录、`properties` 按 ISO-8859-1 读、`DRAWBUFFERS` 和 `RENDERTARGETS` 取靠后的那个、程序的回退链（`ProgramId`）。
- `drynessHalflife` 在 Iris 里写进了 `wetnessHalfLife`，是它的错误，照搬。
- 不同：一个程序的 include 出错只坏这一个程序，Iris 是整个包读不进。错误带原文件的行号：展开时记着每一行来自哪里。
- zip 解压有上限（单个文件 256 MB、合计 1 GB、2 万个文件），带 `..`、绝对路径、盘符的条目丢掉。
- 远景当成 Distant Horizons：`DISTANT_HORIZONS` 宏由调用方的设置决定，默认有。

### D4 绑定布局照 Iris 的 Vulkan 路径

- set 0 binding 0：每帧块（Iris 的 `UniformPlan.frame`），std140，整个包共用一个布局，按名字排序，只放有程序用到的。两遍做：先并行解析全部程序、收集用到的 uniform，再改写。
- set 0 binding 1：变换块，固定布局（`iris_DynamicTransforms` 加投影、法线矩阵和两个逆矩阵）。
- push constant：固定布局，前 20 字节和 Iris 的 `VulkanPushConstants` 相同（`atlasSize`、`entityId`、`iris_currentAlphaTest`、`renderStage`），后面加 `blockEntityId`、`currentRenderedItemId`、`entityColor`，不超过 128 字节。
- set 1：采样器，按名字排序，第 i 个的图像在 2i、采样器在 2i+1。Iris 用描述符堆（`VK_EXT_descriptor_heap`），这里不用：naga 的前端不认组合采样器，分开放也不依赖扩展。
- 标准表和自定义 uniform 都没有的名字当常量（Iris `resolveDefaults`）。包里声明的类型和表里不一样时：分量数相同就转换（iterationT 把 `hideGUI` 声明成 int，表里是 bool），否则和 OpenGL 里设不进去一样，保持初值。
- `centerDepthSmooth` 不进块，换成读 1×1 的贴图 `iris_centerDepthSmooth`（`CompositeDepthTransformer`）；`gtextureSize` 换成 `textureSize`。
- `gcolor` 在几何程序里是正在用的贴图，在全屏程序里是 `colortex0`，全屏程序里不改名。
- 不给 `MC_GL_EXT_*`、`MC_GL_ARB_*` 这类扩展宏：设备支持什么由下一步接进渲染时决定。
- 顶点输入用固定的位置表；阶段间的变量拆成标量或向量各占一个位置。

### D5 Vulkan 和 OpenGL 的差别，逐条

| 差别 | 怎么处理 |
|---|---|
| 裁剪空间深度 -1～1 和 0～1 | 包里的投影矩阵都给 OpenGL 式的（-1～1、正向），顶点着色器最后换算：主画面 `z = 0.5*(w - z)`（反向深度），阴影 `z = 0.5*(z + w)`。照 `DepthTransformer.transformPosition` |
| 反向深度图 | 直接读 `depthtex0/1/2`、`gdepthtex`、`dhDepthTex*` 的地方改成 `1 - 读到的值`；深度图传进函数时给这个函数另造一份。包用自定义贴图顶掉这个名字时不换。照 `invertDepthReads` |
| `gl_FragCoord.z`、`gl_FragDepth` | 主画面的程序里都换成 1 减。照 `DepthTransformer.transform` |
| 上下翻转 | 不翻。所有中间画面第 0 行存的是 OpenGL 的最下面一行，uv、`gl_FragCoord.y`、`dFdy`、`texelFetch` 的数字都和 OpenGL 一样。最后贴到屏幕时翻一次，由引擎做。naga 输出时关掉它的 y 翻转 |
| 正反面 | 不翻 y 时数字坐标和 OpenGL 相同，而 Vulkan 算面积的符号相反，所以建管线时 `frontFace` 要写 `CLOCKWISE`，`gl_FrontFacing` 才对。Iris 也是这样（`VulkanGraphicsPipeline`） |
| `gl_FragCoord` 的原点 | 同上，数字一样，不处理 |
| 投影矩阵由谁换 | Iris 在着色器里用 `iris_undoRevZ` 把原版的反向矩阵还原；这里由引擎直接给 OpenGL 式的矩阵，着色器里不还原。数学结果相同，少一次计算 |
| 顶点着色器里的 `texture()` | 没有导数，换成第 0 级 |
| 不变性 | `gl_Position` 标 `invariant`，照 `CommonTransformer` |

### D6 naga 前端的缺口和改写

拆组合采样器；函数的采样器形参去掉，按传进来的具体采样器各造一份函数，深度图要不要反过来读也在这时定；`textureGather` 先写成有特定名字的包装函数，解析成 IR 后把里面的采样改成 gather；不写长度的数组补长度；初值里有 naga 算不了的函数的常量改成普通全局变量，在入口处按顺序赋值；标量取 `.xxx` 换成构造；数组元素当 `out`、`inout` 参数时经过临时变量；函数末尾补 `return`；`modf`、`^^`、`matrixCompMult` 展开；数组的数组摊平成一维；带数组成员的结构体逐个元素赋值和构造（naga 给结构体里的数组定的步长和外面的不同，整个赋值通不过校验）；块里的 `bool` 存成 `int`；隐式转换全部写出来；用户的函数和全局变量全部改名，避开重载和保留字。没用到的函数、全局变量去掉。

另照 `CompatibilityTransformer`：`fract(sin(dot(v, vec2(a, b))) * 大数)` 换成整数哈希（NVIDIA 的 Vulkan 驱动上原式精度不够）。

### D7 自定义 uniform

照 `kroppeb.stareval` 和 `IrisFunctions`。类型有 bool、int、float、向量和矩阵分量。`smooth` 的状态放在求值器里，时间由调用方给，测试好写。随机函数的种子由调用方给。

### D8 缓存

一个包一个文件，名字是键的 SHA-256。键包含：翻译器版本号、包里全部文件的内容、和默认不同的选项、环境宏。文件末尾带内容的 SHA-256，读的时候核对，对不上当没有。先写临时文件再改名。失败的程序也存，不用每次重试。

### D9 健壮性

预处理的输出上限 64 MB、一次预处理里宏展开产生的记号最多 400 万个；解析器的嵌套深度上限 256，超过报错；函数调用、初值、结构体成员最多套 256 层，语句和表达式跨函数累计最多 8000 层；翻译在大栈的线程里跑。

### D10 测试

- `scenario_shaderpack_loader`、`scenario_shaderpack_glsl`：CI 上跑，用测试目录里自己写的小光影包和内联源码。SPIR-V 用 naga 的 SPIR-V 前端读回来核对装饰（`spv-in`，只在测试依赖里开）。
- "算出来的值不变"和"顶点输出的深度"：测试辅助里写一个小解释器跑 naga 的 IR（只支持标量、向量、数组、控制流），不需要显卡。
- `jar_shaderpack_pilots`：读本机的两个试点包，进 `tools/ci/test.ps1` 的本机清单，找不到就失败。找的顺序照 `crates/structure`：环境变量 `RMC_SHADERPACKS`、工作区的 `reference/参考光影`、主工作区的同名目录。
- 仓库外另做两项核对，结果写进 `review.md`：官方 SPIRV-Tools 的校验（`shaderc.dll` 里导出的），和用 shaderc 编同一份中间产物。

## Risks / Trade-offs

- [naga 的校验过了，显卡驱动不一定认] → 收尾前用 spirv-val 过一遍；真正建管线在下一步。
- [只对照了两个包，别的包有别的写法] → 再下一两个常用的包当额外数据，过不了的写进 `debt.md`。
- [自己写的 GLSL 解析器有错，翻出来能过校验但意思变了] → 解释器测试守住最容易错的几类；下一步接进渲染后看画面。
