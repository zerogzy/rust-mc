## MODIFIED Requirements

### Requirement: 翻译不了的说清楚

翻译器 SHALL 逐个程序给结果：成功、不支持（写明是哪种功能）、出错（写明原因和位置）。计算着色器单独给结果，不和同名的全屏程序算在一起。一个程序失败不影响别的；任何输入都不能让进程崩溃。

#### Scenario: 不支持的功能

- **WHEN** 没有官方 shaderc 时，包里有带几何着色器的程序；另外还有带曲面细分着色器的程序、用 `atomic_uint` 的、用自定义 uniform 块的
- **THEN** 四个都标成不支持，写着各自的功能名；包里别的程序照常翻译

#### Scenario: 坏源码不崩

- **WHEN** 翻译截断的源码、随机改掉几个字符的源码、括号嵌套 1 万层的源码、把自己展开成很多份的宏
- **THEN** 每一个都在 5 秒内返回结果，不崩溃

## ADDED Requirements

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
