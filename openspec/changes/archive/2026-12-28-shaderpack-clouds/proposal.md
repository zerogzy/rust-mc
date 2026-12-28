# 光影包里的原版云（shaderpack-clouds）

## Why

选了光影包，天上就没有云了：引擎的云是逐像素算的，没有几何体，`gbuffers_clouds` 一直不画。BSL、Complementary 都有"用原版云"的选项，选了以后天是空的。Iris 里这些包画的是原版的云。

## What Changes

- 选了光影包时，照 26.3 `CloudRenderer.buildMesh` 建云的网格，用包的 `gbuffers_clouds` 画，画在水和玻璃之后、雨雪之前。给包的顶点数据照 Iris。
- `shaders.properties` 的 `clouds` 盖过视频设置的「云」；没写的听视频设置的。
- `cloudTime` 填上实际的值，原来一直是 0。
- 主画面投影的远裁剪面照原版算上「云层距离」，不然远处的云被切掉。

## 会感觉到的

- 用原版云的光影包天上有云了。没写 `clouds=off`、也没有 `gbuffers_clouds` 的包，照 Iris 的回退链用 `gbuffers_textured` 画云。
- 光影包读到的 `gbufferProjection` 里，远裁剪面变远了（默认设置下从视距的 4 倍变成 2048 格）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `shaderpack-pipeline`：「几何体走各自的程序」加上云；新增「光影包里的云」。

## Impact

`crates/gfx/src/pack/`（新文件 `clouds.rs`，管线、绘制次序）、`crates/shaderpack/src/values.rs`（场景数据、投影）、`crates/client/src/`（把云的贴图、颜色、设置交给光影包，加一个截图视图）。没选光影包时不变。协议、存档、设置文件不变。
