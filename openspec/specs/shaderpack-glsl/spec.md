# shaderpack-glsl Specification

## Purpose

把光影包的 GLSL 翻译成 Vulkan 用的 SPIR-V，并给出每个程序要的 uniform、采样器、顶点输入和输出目标；规则照 Vulkan 版 Iris。翻不了的逐个程序说清原因，结果存磁盘缓存。只有翻译，还没接进渲染。

## Requirements

### Requirement: 预处理

翻译器 SHALL 自己做 GLSL 预处理：`#define`（带参数和不带的）、`#undef`、`#if` 系列、`defined`、整数表达式、`##`、续行、注释，并提供 Iris 的环境宏（`MC_VERSION`、`MC_GL_VERSION`、`MC_GLSL_VERSION`、`MC_OS_*`、`IS_IRIS`、`DISTANT_HORIZONS` 等）。错误 SHALL 写出原文件名和行号。

#### Scenario: 宏和条件

- **WHEN** 源码用到带参数的宏、宏里嵌宏、`#if defined A && (B + 1) * 2 > 5`、`#elif`、`a ## b`、跨行的宏、没定义的名字当 0
- **THEN** 展开结果和手算的一致；宏展开到自己的名字时停下

#### Scenario: 环境宏

- **WHEN** 程序里写 `#if MC_VERSION >= 260300 && defined IS_IRIS && defined MC_OS_WINDOWS`，另一处写 `#ifdef DISTANT_HORIZONS`
- **THEN** 在 Windows、26.3 上第一处成立；第二处跟着"有没有远景"的设置变

#### Scenario: 错误的位置

- **WHEN** `lib/a.glsl` 第 3 行有语法错误，被 `final.fsh` 包含
- **THEN** 错误写着 `lib/a.glsl` 和第 3 行

### Requirement: 换掉兼容模式的内置量

翻译器 SHALL 照 Iris 换掉 OpenGL 兼容模式的写法：`gl_Vertex`、`gl_Normal`、`gl_Color`、`gl_MultiTexCoord0`～`7`、各个内置矩阵、`ftransform()`、`gl_TextureMatrix`、`gl_FragData`、`gl_FragColor`、`gl_Fog`、`attribute`、`varying`，以及 `texture2D`、`shadow2D` 一类的老函数名。引擎要给的数据 SHALL 出现在清单里。

#### Scenario: 画几何的程序

- **WHEN** 顶点着色器写 `gl_Position = ftransform(); uv = (gl_TextureMatrix[0] * gl_MultiTexCoord0).xy; lm = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy; c = gl_Color; n = gl_NormalMatrix * gl_Normal;`，并声明 `attribute vec4 mc_Entity;`、`attribute vec4 at_tangent;`
- **THEN** 翻译成功并通过 SPIR-V 校验；清单的顶点输入里有位置、贴图坐标、光照坐标、颜色、法线、方块编号、切线，位置编号是固定表里的

#### Scenario: 全屏的程序

- **WHEN** `composite` 用同样的写法
- **THEN** 顶点输入只有位置和贴图坐标，颜色当全白，投影是把 0～1 的方块铺满屏幕的那一个

#### Scenario: 远景的程序

- **WHEN** `dh_terrain` 用 `gl_Vertex`、`gl_Color`、`dhMaterialId`、`dhProjection`
- **THEN** 翻译成功，清单里有远景的顶点输入和这些 uniform

#### Scenario: 老函数和片元输出

- **WHEN** 片元着色器用 `texture2D`、`texture2DLod`、`shadow2D(...).r`，写 `gl_FragData[0]` 和 `gl_FragData[1]`，注释是 `DRAWBUFFERS:27`
- **THEN** 翻译成功，清单写着输出 0 去 `colortex2`、输出 1 去 `colortex7`

### Requirement: uniform 和绑定

翻译器 SHALL 照 Iris 的 Vulkan 路径收 uniform：每帧更新的收进一个 std140 块，整个包共用一个布局，只放有程序用到的；每次绘制更新的放在固定布局的变换块和 push constant 里，各个包都一样。标准表和自定义 uniform 里都没有的名字当常量：有初值用初值，没有是 0。两个阶段里的同一个采样器绑定 SHALL 相同。

#### Scenario: 布局和 SPIR-V 一致

- **WHEN** 两个程序用到 `frameTimeCounter`、`cameraPosition`、`isEyeInWater`、`hideGUI`（bool）、`gbufferModelView`、`eyeBrightness`、自定义的 `uniform.vec2.jitter`，另外声明了没用的 `sunAngle`、没人登记的 `uniform float foo = 2.0` 和 `uniform float bar`
- **THEN** 两个程序的每帧块布局相同，清单里的偏移、大小和 SPIR-V 里的装饰逐个相同；没有 `sunAngle`、`foo`、`bar`；`foo` 是常量 2，`bar` 是 0；`hideGUI` 按 `int` 存

#### Scenario: 采样器

- **WHEN** 顶点和片元都用 `noisetex`，片元还用 `sampler2DShadow shadowtex0`、`sampler3D`、声明了没用的 `colortex9`
- **THEN** 清单有三个采样器，写着名字、维数、是不是阴影比较、绑定号，和 SPIR-V 里的一致；没有 `colortex9`

### Requirement: 阶段之间的接口

翻译器 SHALL 按名字对上顶点的输出和片元的输入，给出相同的位置；矩阵、数组拆开放。片元读了而顶点没写的输入照 Iris 补成 0；两边分量数不同的按片元要的补齐或截断。

#### Scenario: 位置对得上

- **WHEN** 两个阶段传 `mat3 tbn`、`flat int id`、`vec2 uv[2]`、`vec3 a`，声明的先后不同
- **THEN** 两份 SPIR-V 里每个位置的类型、`Flat` 装饰都一致，没有重叠

#### Scenario: 对不上的输入

- **WHEN** 片元读 `vec4 b`，顶点没有声明；片元读 `vec3 c`，顶点写的是 `vec2 c`
- **THEN** 翻译成功；片元拿到的 b 是 0，c 的第三个分量是 0

### Requirement: Vulkan 和 OpenGL 的差别

光影包里的数学 SHALL 保持 OpenGL 的约定：裁剪空间深度是 -1～1，深度图里近处是 0、远处是 1。引擎的主画面用反向深度（近处 1）、阴影图用正向深度（近处 0），差别由翻译器在顶点输出、`gl_FragCoord.z`、`gl_FragDepth` 和读深度图的地方换算。画面不上下翻转，由引擎在最后贴到屏幕时翻一次。

#### Scenario: 顶点输出的深度

- **WHEN** 顶点着色器算出的 `gl_Position` 分别在近平面（z = -w）和远平面（z = w）
- **THEN** 主画面的程序输出的 z/w 是 1 和 0，阴影程序是 0 和 1；y 不变

#### Scenario: 读深度

- **WHEN** 片元着色器直接用 `texture2D(depthtex0, uv).r`、把 `depthtex1` 传给自己写的函数再采样、同一个函数又用在 `colortex0` 上、读 `gl_FragCoord.z`、写 `gl_FragDepth`
- **THEN** 两处深度采样、`gl_FragCoord.z`、`gl_FragDepth` 都是 1 减原值，`colortex0` 的采样不变

### Requirement: 老写法和编译器的缺口

翻译器 SHALL 处理光影包常见而 naga 不直接支持的写法，每一种都翻译成功并通过校验。

#### Scenario: 逐种写法

- **WHEN** 逐个翻译用到下列写法的小程序：`textureGather` 及取第几个分量、不写长度的数组、常量里用 `transpose` 和 `inverse`、标量取 `.xxx`、数组元素当 `inout` 参数、函数末尾缺 `return`、`modf`、`^^`、`matrixCompMult`、二维数组、`const` 形参、`int` 和 `float` 混用、重载函数、用 `sample`、`texture` 当变量名
- **THEN** 全部翻译成功并通过 SPIR-V 校验

#### Scenario: 算出来的值不变

- **WHEN** 把二维数组的下标、`inout` 的先后、短路运算、`modf`、`^^` 写成常数算式，在解释器里跑翻译后的程序
- **THEN** 结果和按 GLSL 规范手算的一致

### Requirement: 翻译不了的说清楚

翻译器 SHALL 逐个程序给结果：成功、不支持（写明是哪种功能）、出错（写明原因和位置）。计算着色器单独给结果，不和同名的全屏程序算在一起。一个程序失败不影响别的；任何输入都不能让进程崩溃。

#### Scenario: 不支持的功能

- **WHEN** 没有官方 shaderc 时，包里有带几何着色器的程序；另外还有带曲面细分着色器的程序、用 `atomic_uint` 的、用自定义 uniform 块的
- **THEN** 四个都标成不支持，写着各自的功能名；包里别的程序照常翻译

#### Scenario: 坏源码不崩

- **WHEN** 翻译截断的源码、随机改掉几个字符的源码、括号嵌套 1 万层的源码、把自己展开成很多份的宏
- **THEN** 每一个都在 5 秒内返回结果，不崩溃

### Requirement: 确定的结果和磁盘缓存

同一个包、同样的选项和环境，翻译结果 SHALL 逐字节相同，和线程数无关。翻译结果 SHALL 能存到磁盘，按包的内容、选项、环境宏、翻译器版本查找；缓存文件坏了当作没有。

#### Scenario: 结果确定

- **WHEN** 同一个包用 1 个线程和 8 个线程各翻译一遍
- **THEN** 每个程序的 SPIR-V 和清单都相同

#### Scenario: 命中和失效

- **WHEN** 翻译一遍后再来一遍；改一个选项再来；改包里一个文件再来
- **THEN** 第二遍来自缓存且结果相同；后两次重新翻译

#### Scenario: 坏缓存

- **WHEN** 把缓存文件截断、改掉中间几个字节、换成空文件
- **THEN** 每次都重新翻译，结果正确，缓存被换成好的

### Requirement: 标准 uniform 名字表

引擎 SHALL 有一张照 Iris 列的标准 uniform 表：名字、类型、含义、每帧还是每次绘制，引擎现在给得出还是给不出，给不出的写明原因。

#### Scenario: 表是完整的

- **WHEN** 拿两份清单和表对照：Iris 源码里登记的名字（写在测试里），和试点包里没有当成自定义 uniform 声明的名字
- **THEN** 每个名字都在表里，类型一致（包把 bool 声明成 int 算一致，两者在块里都存成 int）；没有重名；给不出的都有原因

### Requirement: 真实的包翻译得过

引擎 SHALL 能翻译 Derivative 和 iterationT 的光栅程序，得到的 SPIR-V 通过 naga 的校验。翻不过的逐个列出原因，写在测试里；数量变多时测试失败。

#### Scenario: 两个试点包

- **WHEN** 用默认选项、每个预设各翻译一遍两个包里全部可用的程序
- **THEN** 除测试里逐个列明的以外全部成功；列明的要么带几何着色器或计算着色器，要么是包自己的源码在那个预设下有错（写明是哪一处）

### Requirement: 图像和 SSBO

翻译器 SHALL 在顶点、几何、片元、计算着色器里翻译 `image.<名字>` 声明过的图像（一、二、三维，浮点、整数、无符号）和 `imageLoad`、`imageStore`、`imageSize`、`imageAtomic*`，以及 `bufferObject.<编号>` 声明过的 std430 `buffer` 块。图像的格式 SHALL 写实际建的那个。没声明过的图像和编号、种类和格式对不上的 SHALL 是错误，写明名字。

#### Scenario: 顶点着色器写图像

- **WHEN** `shadow.vsh` 用 `imageStore` 写声明过的 `uimage3D`，片元着色器用它的采样器名读
- **THEN** 翻译成功，清单里有这张图像和它的绑定号，SPIR-V 里这个绑定是三维的存储图像

#### Scenario: 原子操作

- **WHEN** 对 `r32ui` 的图像用 `imageAtomicMax` 并用它返回的值，对 `r8ui` 的也用
- **THEN** 前一个翻译成功，只执行一次；后一个是错误，写着图像的名字

#### Scenario: std430 的块

- **WHEN** 计算着色器声明 `layout(std430, binding = 0) buffer B { uint n; vec4 list[]; } b;`，读 `b.n`、写 `b.list[i]`
- **THEN** 翻译成功，清单里有 0 号缓冲，SPIR-V 里 `list` 的偏移是 16、步长是 16

#### Scenario: 没声明的

- **WHEN** 着色器用了 `shaders.properties` 里没有的图像，或者没有的缓冲编号
- **THEN** 是错误，写着它的名字或编号
