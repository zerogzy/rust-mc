# 设计

对照 26.3：`CloudRenderer`（`prepare`、`buildMesh`、`buildExtrudedCell`）、`core/clouds.vsh`、`core/clouds.fsh`、`LevelExtractor`（云的颜色、高度、世界刻数）、`AtmosphericFogEnvironment.setupFog`（`cloudEnd`）、`WeatherAttributes`、`Options.cloudStatus`、`Options.cloudRange`、`VideoSettingsScreen.qualityOptions`、`DeltaTracker.Timer.getGameTimeDeltaPartialTick`。

## D1 云在哪，在 CPU 上算

`gfx::post::clouds::place` 照 `CloudRenderer.prepare`：`(刻数 % (贴图宽 × 400)) + 不足一刻的部分`，乘 `0.030000001F`，加到相机 x 上；z 加 `3.96F`；按贴图大小回绕；得到云格和格内位置。相机坐标全程双精度。结果放进 `Frame.clouds`。

面板的"飘动速度倍数"乘在刻数上，1 倍时和原版逐位相同。

## D2 刻数

用客户端副本的 `Level::game_time`，服务端本来就会发，协议不变。不足一刻的部分平常是 `pt`，`/tick freeze` 时是 1（`getGameTimeDeltaPartialTick(false)`），否则冻结时云会来回抖。

## D3 设置

- `clouds`：`"false"`、`"fast"`、`"true"`，和原版 `CloudStatus` 存的名字一样；默认 `"true"`。
- `cloud_range`：2 到 128，默认 128，超出的收回范围里。
- 位置照 `qualityOptions` 的先后：渲染距离、云、菜单背景模糊、云渲染距离，自己加的远景两项排在后面。

和面板参数怎么合：样式取两边更低的一档；距离是面板的值乘 `视频设置 / 128`。两边都是默认值时就是原版，面板调过的预设在视频设置没动时不变。

## D4 已经对得上、不改的

形状（12×12×4、alpha < 10 是空）、侧面朝向规则、在云里看到内侧面、亮度 0.7/1/0.8/0.9、云底 192.33、颜色时间线、雨雷时的颜色、`1 - 距离 / min(云距离 × 16, 2048)` 的淡出。

## D5 有意和原版不一样的（早就有，不在这里改）

- 云是逐像素算的，不是几何体。淡出按每个像素的距离算，原版在面的顶点上算再插值，12 格以内的差别看不出来。
- 半透明方块盖在云上面，隔着玻璃看得到云；和原版打开"改进的透明度"时一样，原版默认画法里玻璃后面的云看不到。
- Boss 的雾（`shouldCreateWorldFog`）整个引擎都还没有，云雾也就没有收近。
- 云的贴图一律用官方 jar 里的，不跟着资源包换。
