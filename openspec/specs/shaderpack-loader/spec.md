# shaderpack-loader Specification

## Purpose

读 OptiFine、Iris 格式的光影包：文件、选项和预设、`shaders.properties`、源码里的约定、编号表、自定义 uniform、语言文件，给出每个维度的程序清单。包是不可信的数据，坏包只返回错误。只有读取，还没接进渲染。

## Requirements

### Requirement: 读光影包的文件

引擎 SHALL 能从文件夹和 zip 读光影包，两种来源得到的结果相同。包的根是名为 `shaders` 的目录；zip 里它可以在外面多套一层目录。包是不可信的数据：读坏包 SHALL 返回错误，不崩溃，也不读包以外的文件。

#### Scenario: 文件夹和 zip 读出来一样

- **WHEN** 同一个包分别以文件夹、zip、外面多套一层目录的 zip 读入
- **THEN** 三次得到的程序清单、选项、内容哈希都相同

#### Scenario: 坏包返回错误

- **WHEN** 读一个截断的 zip、一个没有 `shaders` 目录的文件夹、一个不存在的路径
- **THEN** 三次都返回错误，不崩溃

#### Scenario: 往包外指的路径

- **WHEN** zip 里有名为 `shaders/../../evil.txt` 的条目，源码里有 `#include "/../../../secret.glsl"`
- **THEN** 这个条目不出现在包里，include 报找不到文件，不读包外的文件

### Requirement: 程序清单

引擎 SHALL 按 Iris 的名字认程序：gbuffers、shadow、dh、final 各个单独的程序，和 `setup`、`begin`、`shadowcomp`、`prepare`、`deferred`、`composite` 的 0～99 号。一个程序有哪些阶段照文件的扩展名（`.vsh`、`.fsh`、`.gsh`、`.tcs`、`.tes`、`.csh`，计算着色器还有 `_a`～`_z`）。维度目录存在时完全代替根目录的程序；维度对应哪个目录照 `dimension.properties`，没有时照 `world0`、`world-1`、`world1`。

#### Scenario: 认程序和编号

- **WHEN** 包里有 `gbuffers_terrain.vsh/.fsh`、`composite.fsh`、`composite7.vsh/.fsh`、`deferred4_a.csh`、`composite100.fsh`、`notes.fsh`
- **THEN** 清单里有 `gbuffers_terrain`、`composite`、`composite7`、`deferred4`（只有计算着色器），没有 `composite100` 和 `notes`；`composite` 缺的顶点着色器用内置的那份补上

#### Scenario: 维度目录代替根目录

- **WHEN** 根目录有 `final` 和 `composite`，`world-1` 里只有 `final`
- **THEN** 主世界用根目录的两个程序；下界只有 `world-1/final`，没有 `composite`

#### Scenario: dimension.properties

- **WHEN** `dimension.properties` 写 `dimension.dark = minecraft:the_nether mymod:cave` 和 `dimension.main = *`，两个目录都在
- **THEN** 下界和 `mymod:cave` 用 `dark` 的程序，其他维度用 `main` 的

#### Scenario: 缺的程序往回找

- **WHEN** 包里只有 `gbuffers_textured_lit` 和 `gbuffers_basic`
- **THEN** 查 `gbuffers_water` 得到 `gbuffers_textured_lit`，查 `gbuffers_skybasic` 得到 `gbuffers_basic`，查 `shadow` 得到没有

### Requirement: 展开 include

引擎 SHALL 在预处理之前展开 `#include`：以 `/` 开头的从 `shaders` 算起，其余从当前文件所在目录算起。错误 SHALL 说出是哪个文件的哪一行。

#### Scenario: 相对和绝对路径

- **WHEN** `world0/final.fsh` 里写 `#include "/lib/a.glsl"`，`lib/a.glsl` 里写 `#include "sub/../b.glsl"`
- **THEN** 展开后的源码依次含 `lib/a.glsl` 和 `lib/b.glsl` 的内容

#### Scenario: 环和缺文件

- **WHEN** `a.glsl` 和 `b.glsl` 互相包含；另一个程序包含不存在的 `/no.glsl`
- **THEN** 用到它们的程序各得到一条错误，写着文件名和行号；包里别的程序照常可用

### Requirement: 选项

引擎 SHALL 照 Iris 认选项：`#define NAME` 和 `//#define NAME`（要在某处被 `#ifdef` 或 `#ifndef` 引用）、注释里带 `[可选值]` 的 `#define NAME 值`、名单里的 `const` 常量。改选项 SHALL 改写源码里的那一行。选项的值每个包一个文件，用 Java properties 格式，只存和默认不同的。

#### Scenario: 认出选项

- **WHEN** 源码里有 `#define A`（被 `#ifdef A` 引用）、`//#define B // 说明`（被引用）、`#define C`（没人引用）、`#define D 2 // 档位 [1 2 4]`、`const int shadowMapResolution = 2048; // [1024 2048]`、`const int other = 3; // [3 4]`
- **THEN** 选项是 A（开）、B（关，带说明）、D（默认 2，可选 1 2 4）、`shadowMapResolution`（默认 2048）；没有 C 和 other

#### Scenario: 改选项

- **WHEN** 把上面的 A 关掉、B 打开、D 设成 4、`shadowMapResolution` 设成 1024
- **THEN** 展开后的源码里 A 那行被注释掉，B 那行取消注释，D 的值是 4，常量是 1024，其他行不变

#### Scenario: 默认值对不上的选项

- **WHEN** 两个文件里 `#define D` 的默认值不同
- **THEN** D 不算选项，两处源码保持原样，有一条警告

#### Scenario: 存取选项文件

- **WHEN** 只改了 A 和 D，写出选项文件再读回来
- **THEN** 文件里只有 A 和 D 两项，读回来的值和写出前相同；全部改回默认再写时文件被删掉

#### Scenario: 预设

- **WHEN** `profile.LOW = !A D=1`、`profile.HIGH = profile.LOW A D=4 !program.composite`
- **THEN** 选项取 HIGH 的值时当前预设是 HIGH，且 `composite` 被关掉；选项和哪个预设都对不上时没有当前预设；预设互相包含时报错

#### Scenario: 界面布局

- **WHEN** `screen = <profile> A [SUB] <empty> *`、`screen.SUB = D`、`screen.SUB.columns = 1`、`sliders = D`
- **THEN** 主屏依次是预设、A、子屏 SUB、空位、其余没出现过的选项；SUB 屏一列、只有 D，D 是滑条

### Requirement: 自定义 uniform

引擎 SHALL 照 Iris 求 `uniform.<类型>.<名字>` 和 `variable.<类型>.<名字>` 的值：运算符和优先级、函数、`smooth` 的时间平滑、分量访问、整数到浮点的转换。变量之间 SHALL 按依赖先后求值，和写的顺序无关。

#### Scenario: 求值

- **WHEN** 给定输入 `viewWidth = 1920`、`frameCounter = 7`、`biome = 3`，求 `vec2(1.0 / viewWidth, frac(frameCounter / 1.3247179572 + 0.5) * 2.0 - 1.0)`、`if(in(biome, 1, 3), 1.0, biome > 5, 0.5, 0.0)`、`-2 + 3 * 4`、`!(1 > 2) && true`、`shadowModelViewInverse.2.0`
- **THEN** 结果和手算一致，误差不超过 1e-5

#### Scenario: 随时间平滑

- **WHEN** `smooth(x, 1, 2)` 的 x 从 0 跳到 1，按 0.1 秒一帧求 10 帧
- **THEN** 第一帧等于 x；之后每帧向目标靠近，第 10 帧和 Iris 的公式算出来的一致，误差不超过 1e-4

#### Scenario: 写错的表达式

- **WHEN** 一个变量引用不认识的名字，两个变量互相引用，一个写成 `1 + * 2`
- **THEN** 这几个变量各有一条警告并被去掉，其他变量照常求值，不崩溃

### Requirement: 源码里的约定

引擎 SHALL 从片元着色器读 `DRAWBUFFERS`、`RENDERTARGETS` 注释和约定常量（缓冲格式、清空、清空颜色、mipmap、阴影图、`sunPathRotation`、`noiseTextureResolution` 等），没写的取 Iris 的默认值。

#### Scenario: 写哪些渲染目标

- **WHEN** 三个程序分别写 `/* DRAWBUFFERS:035 */`、`/* RENDERTARGETS: 10,2 */` 在 `DRAWBUFFERS` 之后、什么都不写
- **THEN** 目标依次是 0 3 5、10 2、0

#### Scenario: 约定常量

- **WHEN** 源码里有 `const int colortex3Format = RGBA16F;`（在注释块里）、`const bool colortex3Clear = false;`、`const vec4 colortex1ClearColor = vec4(1.0, 0.5, 0.0, 1.0);`、`const int shadowMapResolution = 4096;`、`const float sunPathRotation = -35.0;`、`const bool colortex5MipmapEnabled = true;` 一类的写法
- **THEN** 每一项读对；没写的缓冲是 `RGBA`、清空，`noiseTextureResolution` 是 256，`shadowDistance` 是 160

### Requirement: 编号表

引擎 SHALL 把 `block.properties`、`item.properties`、`entity.properties`、`particle.properties` 读成"编号对到方块状态、物品、实体、粒子"的表，名字用原版的，没写命名空间的当 `minecraft`。

#### Scenario: 方块

- **WHEN** 写 `block.10 = stone oak_stairs:half=top:facing=east mymod:thing`，`block.11 = oak_stairs`，用反斜杠续行，续行中间夹着 `#if`
- **THEN** 东向、上半的橡木楼梯是 10，其他橡木楼梯是 11，`mymod:thing` 是 10，没写的方块没有编号；条件不成立的那几行不算

#### Scenario: 物品、实体、粒子

- **WHEN** 写 `item.5 = torch minecraft:lantern`、`entity.7 = zombie`、`particle.3 = flame`
- **THEN** 火把和灯笼的编号是 5，僵尸是 7，火焰粒子是 3

#### Scenario: 标签和渲染层

- **WHEN** 写 `block.20 = %minecraft:leaves`、`layer.translucent = glass`，标签 `leaves` 含橡树叶
- **THEN** 橡树叶的编号是 20，玻璃的渲染层是半透明

### Requirement: 语言文件

引擎 SHALL 读 `shaders/lang/*.lang`，按语言代码（不分大小写）给出选项、选项值、子屏、预设的显示文字，当前语言没有的退回 `en_us`。

#### Scenario: 选项的显示文字

- **WHEN** `en_US.lang` 有 `option.A=Alpha` 和 `option.B=Beta`，`zh_CN.lang` 有 UTF-8 的 `option.A=甲`
- **THEN** 中文里 A 显示"甲"、B 显示"Beta"

### Requirement: 真实的包读得进

引擎 SHALL 把 Derivative 和 iterationT 的程序、选项、全部 properties 读进来，没有错误。测试找不到包时 SHALL 失败，不能跳过。

#### Scenario: 两个试点包

- **WHEN** 用默认选项读两个包
- **THEN** 都读成功；每个维度的程序数和磁盘上的文件对得上；没有一条 include 错误；`shaders.properties`、`block.properties`、`item.properties`、`entity.properties` 里条件成立的每一行都读成了数据，剩下的警告逐条在测试里列明

### Requirement: shaders.properties 里的指令

引擎 SHALL 把 `shaders.properties` 读成结构化的数据：布尔开关、`program.*.enabled`、`blend.*`、`alphaTest.*`、`scale.*`、`size.buffer.*`、`flip.*`、`texture.*`、`customTexture.*`、`shadow.*`、`image.*`、`bufferObject.*`、`iris.features.*` 等。文件先用环境宏和选项预处理。认不出的键 SHALL 记警告并忽略。

#### Scenario: 渲染指令

- **WHEN** 文件里有 `blend.gbuffers_water = SRC_ALPHA ONE_MINUS_SRC_ALPHA ONE ZERO`、`blend.gbuffers_water.colortex4 = off`、`alphaTest.gbuffers_terrain = GREATER 0.25`、`scale.composite2 = 0.5 0.25 0.5`、`size.buffer.colortex3 = 0.5 0.5`、`size.buffer.colortex5 = 256 128`、`flip.composite1.colortex5 = true`、`clouds = off`、`oldLighting = false`
- **THEN** 每一项都读成对应的值：`colortex3` 是相对尺寸，`colortex5` 是像素尺寸

#### Scenario: 条件里的指令

- **WHEN** `#if MC_VERSION >= 260300` 里外、`#ifdef A` 里外各写不同的 `sun` 和 `moon`
- **THEN** 取条件成立的那份；把选项 A 改掉以后结果跟着变

#### Scenario: 关掉程序

- **WHEN** `program.composite3.enabled = A && !B`，`program.world-1/final.enabled = false`
- **THEN** A 开 B 关时 `composite3` 可用，A 关时不可用；下界的 `final` 不可用，主世界的可用

#### Scenario: 自定义贴图

- **WHEN** 写 `texture.noise = tex/n.png`、`texture.composite.colortex4 = tex/a.png`、`texture.deferred.colortex5.1 = tex/v.bin TEXTURE_3D RGBA8 4 4 4 RGBA UNSIGNED_BYTE`、`customTexture.lut = minecraft:dynamic/lightmap_1`、`texture.composite.depthtex0 = tex/no.png`
- **THEN** 得到包内 PNG、三维原始数据（尺寸和格式读对）、游戏的光照图三种来源；PNG 旁边 `.mcmeta` 里的 `blur`、`clamp` 读出来；不存在的那张记警告

#### Scenario: 自定义图像和 SSBO 的声明

- **WHEN** 文件里有 `image.vox = voxtex red_integer r8ui unsigned_int true false 32 16 32`、`image.half = none rgba rgba16f half_float false true 0.5 0.5`、`bufferObject.0 = 256`、`bufferObject.1 = 16 true 1 0.5`
- **THEN** `vox` 是三维、每帧清、采样器叫 `voxtex`；`half` 是画面一半大的二维图像、没有采样器；0 号缓冲 256 字节，1 号按画面大小算；「不支持」清单里没有它们

#### Scenario: 还不支持的标出来

- **WHEN** 文件里有 `bufferObject.2 = 64 data/init.bin`、`indirect.composite = 0 0`，`iris.features.required = TESSELLATION_SHADERS`
- **THEN** 都读成数据，并出现在包的「不支持」清单里，每条写着是什么
