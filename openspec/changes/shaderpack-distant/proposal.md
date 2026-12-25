# 选了光影包以后的远景，加计算着色器

## Why

选了光影包以后，视距以外什么都没有画：远处的山没了，只剩天空和雾。远景是这个引擎最显眼的东西。市面上的光影包大多带一组给 Distant Horizons 用的 `dh_*` 程序，照 Iris 对接它的做法，就能让包自己画远景。另外 Derivative 的 `deferred4` 是计算着色器，现在跳过了，环境光的降噪少一步。

## What Changes

- 选包以后，远景由包的 `dh_terrain`、`dh_water` 画，阴影里的远景由 `dh_shadow` 画；宏、uniform、深度图、材质编号照 Iris。
- 包没有 `dh_terrain` 时不画远景，和 Iris 一样。
- 计算着色器（`*.csh`）按 Iris 的先后跑，能读写 `colorimgN`、`shadowcolorimgN`。
- 截图视图加 `far`，再试 Complementary Reimagined 和 BSL 两个包。
- 没选光影包时画面、帧时间、显存、内存都不变。

不做：选项界面、给不带云的包画云、曲面细分、SSBO、自定义图像、LabPBR、别的维度。

## Capabilities

### New Capabilities

- `shaderpack-distant`: 选了光影包以后的远景，和计算着色器。

### Modified Capabilities

- `shaderpack-glsl`: 计算着色器翻得过了，「不支持的功能」里只有计算着色器的程序换成用到自定义图像的计算着色器。

## Impact

- `crates/shaderpack`：翻译加远景的取数和逐像素分圈、计算着色器；规划加计算程序；`dh*` 的取值照 Iris 改准。
- `crates/gfx`：`src/pack/` 加远景的深度图和绘制、计算管线；`terrain.rs`、`cull.wgsl` 在选了包时把远景分成单独一份命令。
- `crates/client`：材质对应的 `dhMaterialId`、远景距离、`far` 视图。
