# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| camera-controller | 没有模组 | `client/src/scenario_camera_controller.rs` `vanilla_without_mods` |
| | 挪了镜头 | 同上 `moved_camera` |
| | 登记两次 | 同上 `registered_twice` |
| realcamera / 镜头长在头上 | 跟着头 | 同上 `sits_on_the_head`（要用玩家模型，放在客户端） |
| | 不穿墙 | `mods/realcamera/src/core.rs` `stays_out_of_walls` |
| realcamera / 什么时候不用 | 爬完再等 13 刻 | 同上 `crawling_delay` |
| realcamera / 按键和配置 | 开关存得住 | `mods/realcamera/tests/scenario_realcamera.rs` `f6_is_saved` |

另加：`off_when_told`、`rules`、`adjust_keys`、`broken_file_falls_back`。

## 搬走的断言

`realcam.rs` 的五个测试：`sits_on_the_head` 进客户端的场景测试，`stays_out_of_walls`、`rules`、`crawling_delay` 进模组，`sliders_round_trip` 里调整键那一半进 `adjust_keys`。滑块存成 0.04 不是 0.0399999 那一条随设置页删掉，没有滑块了。
