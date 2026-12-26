# 任务

做法照 `docs/冲刺.md`「2026-12-25 当天的做法」；审查记录写进 `review.md`。

## 1. 提案

- [ ] 1.1 写 proposal、design、specs、tasks，`openspec validate realcamera-mod --strict` 通过，提交。

## 2. 接口

- [ ] 2.1 `CameraController`、`register_camera_controller`，`camera.rs` 改成问它；场景测试 `crates/client/src/scenario_camera_controller.rs`。

## 3. 搬模组

- [ ] 3.1 `mods/realcamera`，底层去掉设置页、按键、`realcam.rs` 里的算法；`realcam.rs` 的五个测试跟着走，场景测试 `mods/realcamera/tests/scenario_realcamera.rs`。

## 4. 收尾

- [ ] 4.1 自查，写 `review.md`、`debt.md`；截图看一次低头；合 origin/main，两半全量在同一个提交上通过；归档、合回。
