# 设计

## D1 绑定

图像、SSBO 接在 set 1 的采样器后面：先采样器（每个占两个号），再图像，再 SSBO。顶点、几何、片元合起来编一次号，同一张图像在两个阶段里是同一个号。计算着色器原来就是「采样器、图像」的次序，不变。

`ImageBinding.target` 从 `Target` 换成 `ImageSource { Target(Target), Custom(String) }`。`Manifest` 加 `images`、`buffers`。

## D2 着色器里的图像

- 类型加维数：`image1D`、`image2D`、`image3D` 和 `i`、`u` 的。`Ty::Image` 从只带 `Scalar` 换成带维数。
- 格式写**实际建的**那个（`image_format(内部格式)`），不照包写的 `layout(r32ui)`：两边对不上在 Vulkan 里是未定义行为。声明的种类（浮点、整数、无符号）和格式对不上是错误。
- `writeonly`、`readonly`、`coherent` 等修饰读进来就丢，格式总写着，不需要它们。
- `imageAtomicAdd/Min/Max/And/Or/Xor/Exchange/CompSwap` 只给 `r32i`、`r32ui`，别的是错误（GLSL 的规定）。返回值要先存下来：有副作用，不能重复算。
- naga 的前端认不了三维图像的写法或者原子操作时，走已有的"naga 翻不过用官方 shaderc 试"，不另写一条路。

## D3 SSBO

`buffer` 块按 std430 原样输出成员，成员的类型用已有的结构体、数组；最后一个成员可以是没写长度的数组。块名、实例名、成员名都换成内部的名字，成员访问变成 `块.成员`。绑定号照 `layout(binding = N)` 去找 `bufferObject.N`，包里没有这一条的是错误。

`uniform` 块（不是 SSBO）照旧不支持。

## D4 一帧里的先后

清图像在帧开头（`IrisRenderingPipeline.beginLevelRendering`），在阴影之前。每一遍之间本来就有全局内存屏障（`build::barrier`，全部阶段、读写都管），图像和缓冲不另加。

体素图是画阴影的时候写的，所以要的是阴影那一遍里的区块，照旧用阴影自己的剔除，不另外扩大范围。

图像和缓冲只有一份，不按「正在飞的帧」分开：下一帧要读上一帧的，GPU 上的帧本来就按提交的先后跑。

## D5 特性

`vertexPipelineStoresAndAtomics`、`fragmentStoresAndAtomics` 显卡有就打开。没有的，`Env` 把 `CUSTOM_IMAGES`、`SSBO` 报成不支持，包自己会退回去（两个包都写在 `iris.features.optional` 里）。
