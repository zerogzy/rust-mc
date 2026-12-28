# 设计

对照 26.3 `CloudRenderer`、`Camera`（`depthFar`）、`LevelRenderer.executeClassicTransparency`，和 Iris 82c5f0ad 的 `VanillaTransformer`（云那几段）、`ShaderKey.CLOUDS`、`MixinOptions_CloudsOverride`、`MixinLevelRenderer`（`cloudTime`）。

## D1 网格

`gfx::pack::clouds` 照 `buildMesh`：一圈一圈往外，`x² + z² ≤ r²`，`r = ⌈云层距离 × 16 / 12⌉`；侧面只在邻格空、朝着相机时出；中间 3×3 格再出朝里的面；流畅只出底面，用顶面的亮度。

原版靠剔除背面丢掉看不见的，我们的管线不剔除，所以在 CPU 上不出这些面：相机在云层里时朝外的顶面、底面，和朝里的面里相机不在里侧的。

位置相对相机所在的云格，每帧的格内偏移走 `ModelOffset`（`gl_Vertex`、`chunkOffset` 都认它），颜色走 `ColorModulator`。这样只在换格、换高低、改设置时重建，和原版一样，平时 400 刻一次。

最多 65536 个面，超出的（最远的）不画。官方贴图在最大距离下最多约 3.8 万个。

## D2 给包的数据

照 Iris：`gl_Vertex` 是相对相机的位置；`gl_Normal` 是面的方向；`gl_Color` 是面的亮度（底 0.7、顶 1、南北 0.8、东西 0.9，alpha 0.8）乘云的颜色；`gl_MultiTexCoord0` 固定 0.5；光照固定 240；`gtexture` 是纯白；`renderStage` 是 20；默认的 alpha 测试是 0.1，默认混合是半透明，写深度。

alpha 比原版多乘一次 0.8，是 Iris 自己的行为，包都是照着它调的，照搬。

## D3 次序

`Clouds` 在规划里早就归在 `deferred` 以后。画在 `gbuffers_water` 之后、`gbuffers_weather` 之前。阴影图里不画，和 Iris 一样。

## D4 设置

`clouds=off|fast|fancy` 盖过视频设置；视距小于 4 个区块时不盖（`MixinOptions_CloudsOverride`）。距离一律听视频设置。云的颜色全透明的维度不画。

## D5 远裁剪面

原版是 `max(视距 × 4, 云层距离 × 16)`，单位格。我们原来只有前一半。云关着也照算，和原版一样。

## D6 验证

- 网格、设置、远裁剪面、`cloudTime`：单项测试。
- 画面：仓库里加一个测试包「云包」，`clouds=fast`，云写一种认得出的颜色。视图 `shaderpack:clouds` 抬头看，对屏幕上一片网格点逐个算视线落在哪格云，和截图对。
- 真的包：BSL（`CLOUDS` 选原版）、Complementary（云的样式选原版）改前改后各截一张。
