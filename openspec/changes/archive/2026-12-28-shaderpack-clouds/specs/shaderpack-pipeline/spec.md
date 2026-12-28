## ADDED Requirements

### Requirement: 光影包里的云

选了光影包时，云 SHALL 照 26.3 `CloudRenderer` 的形状、位置和「云层距离」建成网格，用包的 `gbuffers_clouds` 画，在水之后、雨雪之前。顶点数据 SHALL 照 Iris：面的法线，面的亮度乘云的颜色，贴图是纯白。包写了 `clouds` 的听包的，没写的听视频设置的「云」；视距小于 4 个区块时一律听视频设置的。远裁剪面 SHALL 不小于云层距离，`cloudTime` SHALL 跟着世界的刻数走。

#### Scenario: 看得见哪些面

- **WHEN** 高品质，天上只有一块云，在相机的东南边
- **THEN** 相机在云下面时画底面、北面和西面；在云上面时画顶面、北面和西面；在云的高度上时只画北面和西面

#### Scenario: 流畅只有一层

- **WHEN** 样式是流畅
- **THEN** 每块云只有一个朝下的面，亮度是 1

#### Scenario: 钻在云里

- **WHEN** 高品质，相机在一块四周是空的云里面
- **THEN** 画的是这块云朝里的六个面

#### Scenario: 包说了算

- **WHEN** 视频设置是高品质，包写着 `clouds=off`；或者视频设置是关，包写着 `clouds=fast`
- **THEN** 前者不画云，后者画流畅的云；视距是 3 个区块时两者都听视频设置的

#### Scenario: 远处的云不被切掉

- **WHEN** 视距 12 个区块，云层距离 128 个区块
- **THEN** 主画面投影的远裁剪面是 2048 格；云层距离是 2 时是 768 格

#### Scenario: cloudTime

- **WHEN** 世界走到第 1000 刻，不足一刻的部分是 0.5
- **THEN** `cloudTime` 是 30.015；走到第 103400 刻时也是 30.015

#### Scenario: 云包的画面

- **WHEN** 用测试包「云包」跑 `shaderpack:clouds` 视图，抬头看天
- **THEN** 视线落在有云的格子上的点是云的颜色，落在空格子上的不是

## MODIFIED Requirements

### Requirement: 几何体走各自的程序

地形、水、实体、方块实体、手、粒子、云、天气、天空、选中框的线和破坏裂纹 SHALL 各用自己的 `gbuffers_*` 程序；包里没有或者用不了的，照 Iris 的回退链找下一个。阴影用 `shadow` 那一组，云不画进阴影。引擎自己的远景用近处地形的程序：不给包定义 `DISTANT_HORIZONS`，`dh_*` 不用，和没装 Distant Horizons 的 Iris 一样。半透明的实体、粒子在 `deferred` 之前还是之后画 SHALL 照包里的 `separateEntityDraws`、`particles.ordering`、`particles.before.deferred`；选中框和破坏裂纹在 `deferred` 之前画。

#### Scenario: 粒子的先后照包的声明

- **WHEN** 包有 `deferred`，写着 `particles.before.deferred = true`
- **THEN** 粒子在 `deferred` 之前画；去掉这一行，粒子改到 `deferred` 之后

#### Scenario: 程序缺了走回退链

- **WHEN** 包里只有 `gbuffers_textured`，没有 `gbuffers_terrain`、`gbuffers_water`
- **THEN** 地形和水都用 `gbuffers_textured`

#### Scenario: 程序翻不过也走回退链

- **WHEN** `gbuffers_terrain` 翻译失败，`gbuffers_textured_lit` 可用
- **THEN** 地形用 `gbuffers_textured_lit`，日志写明哪个程序、什么原因
