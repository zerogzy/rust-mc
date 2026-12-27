# 光影包的自定义图像和 SSBO（彩色方块光）

## Why

用户 2026-12-26 09:10 定：补上自定义图像和 SSBO，让 BSL、Complementary 的彩色方块光起作用，之后计算着色器出错照 Iris 处理。现在 `iris.features` 里的 `CUSTOM_IMAGES`、`SSBO` 报的是不支持，这两个包的 `shadowcomp.csh` 被跳过，火把、灯笼的光没有颜色。

两个包的做法一样：画阴影时顶点着色器把每个方块的编号写进一张三维的整数图像（体素图），`shadowcomp.csh` 每帧让光在另外两张三维图像里往相邻的格子扩散一步，画地形、合成时按位置采样。

## What Changes

- `image.<名字> = <采样器名> <格式> <内部格式> <类型> <清不清> <相对不相对> <尺寸…>` 建成一维、二维、三维的图像，最多 16 张。写了要清的每帧开头清成 0，不清的留到下一帧；相对尺寸的跟着窗口变。
- 图像在顶点、几何、片元、计算着色器里都能用：`imageLoad`、`imageStore`、`imageSize`、`imageAtomic*`；按采样器名也能当普通贴图采样。
- `bufferObject.<编号> = <字节数> [<相对> <x> <y>]` 建成缓冲，`layout(std430, binding = N) buffer` 块读写它；一开始是 0，内容留到下一帧。
- `iris.features` 里 `CUSTOM_IMAGES`、`SSBO` 改成支持。显卡不许顶点着色器写图像的，照旧报不支持。
- 计算着色器编不过时照 Iris：整个包用不了，回到内置的画法，日志写原因。**原来是跳过那一个、其余照画。**

不做：`bufferObject` 从文件给初值（`<字节数> <文件名>`）、`indirect.*` 间接派发、`atomicCounter`。遇到照旧标成不支持。

## Capabilities

### Modified Capabilities

- `shaderpack-loader`：`image.*`、`bufferObject.*` 读成结构化的数据，不再进「不支持」清单。
- `shaderpack-glsl`：翻译图像和 SSBO；「不支持的功能」换成还不支持的几样。
- `shaderpack-distant`：「计算着色器」里出错的处理；新增自定义图像和 SSBO 的行为。

## Impact

- `crates/shaderpack/src/{shader_props,env,pack,translate}.rs`、`glsl/{parse,lower,print,types}.rs`；翻译结果的格式变了，磁盘缓存的版本加一。
- `crates/gfx/src/pack/{mod,build}.rs`，新文件 `crates/gfx/src/pack/storage.rs`；`context.rs` 打开顶点、片元阶段写图像的两个特性。
- 没选光影包、包里没有这两样时，管线、描述符和显存不变。
