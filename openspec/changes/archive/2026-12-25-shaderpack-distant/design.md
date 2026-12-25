# 设计

## Context

Iris 82c5f0ad（Vulkan 版）对接 Distant Horizons 的做法：远景用单独一张深度图和单独的投影（`dhProjection`）先画，近处的地形后画、直接盖在颜色上；`deferred` 以后画远景的水；包在全屏阶段里看 `depthtex` 是天空时改读 `dhDepthTex`。阴影里 `dhShadow.enabled=true` 时先用 `dh_shadow` 画远景，再画近处。没有 `dh_terrain` 的包，远景整个不画（`cancelUnsupportedPass`）。

引擎的远景是一套和近处同一格式的面（合并过，最大 16×16 格），每一级负责一圈，圈的边界由片元着色器逐像素裁。远处的水不是流体面，是普通实心面里材质为水的那些。

## Decisions

### D1 远景单独一份绘制命令

选了包时（剔除着色器的标志 bit2），第一遍剔除把远景的区段全部放进第 3 份命令，近处的实心面挤进 0～2 份；第二遍不出远景。远景只按视锥剔除、不按遮挡剔：Hi-Z 是从近处的深度建的，而远景要赶在近处前面画。没选包时一条命令都不变。

### D2 远景的顶点

还是着色器自己取数。远景的面走 `pull.glsl` 里单独的分支：位置照 `terrain.wgsl` 的远景算法，颜色是贴图的平均色乘当地的色调（sRGB 数值，DH 的顶点颜色就是平均色），法线六个朝向，光照是满天光、方块光取材质的自发光，`dhMaterialId` 从材质表里取。

`dh_hasTexture()` 仍是假、`dh_sampleTexture()` 是白的：DH 关掉贴图时就是这样，包要能处理。

### D3 逐像素分圈

`dh_*` 的片元着色器开头加一段：不归这一级画的像素丢掉，规则照 `cover.inc` 的 `mine`，要用的相对位置和级别从顶点传过来。最细的那级往里不裁：近处的地形后画、会盖住它，这样近处还没加载好的地方也不露天。

相邻两级重叠的那一条，深度每级往后推千分之一，避免闪。

### D4 水

实心和水在同一份命令里。画 `dh_terrain` 时顶点着色器跳过水面，画 `dh_water` 时跳过不是水的，用 push constant 里的一个数区分。阴影里都画。

### D5 深度和投影

`dhDepthTex0` 是远景画完（含水）的深度，`dhDepthTex1` 是画水之前抄的一份，都是反向的，读的时候和 `depthtex` 一样换算。包没有 `dh_terrain` 时两个名字给主画面的深度（`DHCompat.depthBinding`）。

`dhRenderDistance` 是远景画到的距离，`dhFarPlane` =（它 + 512）× √2（`DHCompatInternal.getFarPlane`）。近平面 Iris 问 DH 要，DH 的源码不在手边，取视距的 0.4；`dhNearPlane` 和 `dhProjection` 用同一个数。有的地方近处还没加载、远景顶上时（`gaps`）取 1 格，免得脚下被近平面切掉。

`DISTANT_HORIZONS`、`DISTANT_HORIZONS_TEXTURES` 在远景开着时定义，不看包有没有 `dh_*`，和 Iris 一样；远景从开变关（或反过来）时重新编译。

### D6 阴影

`dhShadow.enabled` 是真、包有 `dh_shadow` 时画。阴影的剔除多出一份远景的命令，按阴影的范围剔，不按 `shadowDistanceRenderMul`。

### D7 计算着色器

- 一个程序名可以带几个计算着色器（没后缀、`_a`、`_b`……），排在同名的全屏程序前面，按这个次序跑；没有全屏程序的只跑计算。不翻目标（CompositeRenderer）。
- 组数：`workGroups` 是固定的；`workGroupsRender` 乘画面大小再除以组的大小，向上取整；都没写按整个画面（`ComputeProgram.getWorkGroups`）。`shadowcomp`、`shadow` 的按阴影图的大小。
- `colorimgN` 给正在读的那一张，`shadowcolorimgN` 同理（IrisImages）。
- 翻译：语言里加 `image2D` 一类、`imageLoad`、`imageStore`、`imageSize`、`shared`、`barrier`、`gl_GlobalInvocationID` 一类。naga 翻不过的照几何着色器的办法用官方 shaderc 编，编不了就跳过那一个，写日志。
- 图像的格式照目标的实际格式声明，不照包写的：两边对不上在 Vulkan 里是未定义行为。
- 用到自定义图像、SSBO 的仍然不支持，跳过。

### D8 遮挡剔除

上一步发现选包后几乎剔不掉。包的投影有远平面，画出来的深度比剔除算的小一截（约 near/far）。剔除用的矩阵换成包的投影的深度那一行。

## Risks / Trade-offs

- 远景不做遮挡剔除、阴影里也画，面数会涨，只记数字。
- 平均色取的是贴图最小的那级 mip，和 DH 按像素平均的结果有细微差别。
- 引擎的远景没有方块光，夜里远处的村庄不亮；DH 有。
