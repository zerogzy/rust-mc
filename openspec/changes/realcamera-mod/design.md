# 设计

## Decisions

### D1 接口：`ClientRegistrar::register_camera_controller`

NeoForge 只有 `ViewportEvent.ComputeCameraAngles`（改朝向）和 `CalculateDetachedCameraDistanceEvent`，原件靠 Mixin 改 `Camera.setup`。这里合成一个 trait `CameraController`，最多一个，登记两次启动报错：

- `update(&CameraScene) -> Option<CameraView>`：第一人称、醒着、手没被枪占着时每帧问一次；`None` 是原版镜头。`CameraScene` 有：眼睛高度、脚底位置、头的矩阵（脚底坐标）、朝向、碰撞箱高度、姿势、刻数、手上的物品、视角、方块。
- 不满足条件的那些帧调 `reset`，让模组丢掉平滑的状态。
- `CameraView`：比原版眼睛挪了多少、朝向、准星从哪出去（镜头或者眼睛）、身体怎么画（不画、绑在镜头上、整个人）。

画身体要用客户端的模型和顶点，留在底层（`attach`），照 `CameraView` 画。

### D2 模组

算法原样搬过去。配置写成 `realcamera.json`，项目和以前设置页里的一样；按键改了的值当场生效并写回文件。默认关着（`enabled = false`），按 F6 打开，和以前一样。

设置页不搬：原件的设置页靠另一个模组（Cloth Config），本项目的模组界面也还没有滑块。

## Risks

- 枪和它一起用时，拿枪不走真实相机，这条判断留在客户端，等枪搬走时改成事件。
