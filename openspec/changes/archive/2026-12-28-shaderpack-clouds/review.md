# 自己对照一遍

照冲刺的做法不派审查子代理。逐项对着 26.3 的 `CloudRenderer`、`Camera`、`LevelRenderer` 和 Iris 82c5f0ad 看。

## 场景和测试

| 场景 | 测试 |
|---|---|
| 看得见哪些面 | `gfx::pack::clouds::tests::only_faces_towards_the_camera` |
| 流畅只有一层 | `gfx::pack::clouds::tests::fast_clouds_are_one_layer` |
| 钻在云里 | `gfx::pack::clouds::tests::inside_a_cloud_the_inner_faces_show` |
| 包说了算 | `gfx::pack::clouds::tests::the_pack_decides` |
| 远处的云不被切掉 | `shaderpack::values::tests::the_far_plane_reaches_the_clouds` |
| cloudTime | `gfx::pack::clouds::tests::cloud_time_follows_the_world` |
| 云包的画面 | 视图 `--ui-test shaderpack:clouds` |

顶点数据照 Iris 由 `vertices_follow_iris` 守，网格每帧跟着云挪由 `the_mesh_moves_with_the_clouds` 守，云画在 `deferred` 以后由 `scenario_shaderpack` 里原有的那条加上 `Clouds` 守。

## 看图时查过的一处

iterationT 的水面反射改前改后不一样：水那一块约 10% 的像素差超过 10，同一个 exe 重跑只有 0.2%；天和陆地在噪声以内。

原因是远裁剪面从 768 变成 2048（D5）：它的屏幕空间反射按屏幕深度一步步走，步子跟着投影变。它写着 `clouds=off`，也不读 `cloudTime`，别的改动碰不到它。

Iris 交给包的就是原版的投影（`MixinLevelRenderer.iris$setupPipeline`）；另改远裁剪面的 `MixinTweakFarPlane` 作者写明停用了，也没有登记。所以 2048 是对的，原来的 768 是我们少算了一半。规划会话 2026-12-28 定了保留：光影包的事照 Iris。

## 和 Iris 有意不一样的

- 看不见的面在 CPU 上不出，不靠剔除背面（D1）。画面一样。
- 云图固定用官方 jar 的，资源包换不了；引擎自己的云早就这样。

## 没有看到画面的

相机钻在云里（只有单项测试）；云在动；雨雪和云叠在一起。

## 跑过的

- CI `52215707495`（`c09fb522`）：两半都过。变异检查 `52215718341`：南北两面的朝向判断反过来，只有 `only_faces_towards_the_camera` 败。
- 视图 `shaderpack:clouds`：112 个有云的点、790 个没云的点，全对；之后把网格加密了一倍，那一版还没跑。
- 截图 13 张，在 `rust-mc-wt\demo\shaderpack-clouds图\`，逐张看过。
- 帧时间（CI 编的 exe，RTX 4060 Ti，1600×900，视距 12，五轮交替，各轮 p50 的中位数）：BSL 1.528 → 1.564 ms，Complementary 1.626 → 1.700 ms；显卡 1.532 → 1.570、1.631 → 1.705 ms。改前天上是空的，多出来的 0.04、0.07 ms 就是画云。
