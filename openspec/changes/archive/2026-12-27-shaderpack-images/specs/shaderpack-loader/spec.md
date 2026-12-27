## REMOVED Requirements

### Requirement: shaders.properties 的指令

**Reason**：`image.*`、`bufferObject.*` 从「不支持」变成支持，「不支持的标出来」这个场景的例子要换。
**Migration**：换成下面的「shaders.properties 里的指令」，其余场景原样搬过去。

## ADDED Requirements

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

