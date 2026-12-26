# 自查

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| mod-client-frame / 每帧事件 | 先后和世界 | `client/src/scenario_mod_client_frame.rs` `frame_events` |
| mod-client-frame / 画图的变换和裁剪 | 套着用 | `client/src/gui/modgfx.rs` `pose_and_scissor` |
| mod-client-frame / 模组自己算的贴图 | 算一次 | `client/src/scenario_mod_client_frame.rs` `dynamic_texture_is_made_once` |
| mod-client-frame / 界面里的输入框 | 编辑 | `modapi/src/client/edit_box.rs` `editing`、`click_puts_cursor` |
| mod-client-frame / 命令行工具 | 找工具 | `client/src/scenario_mod_client_frame.rs` `cli_tool_is_found` |
| diorama / 世界地图 | 按 M 开关 | `mods/diorama/tests/scenario/diorama.rs` `m_opens_and_closes` |
| diorama / 小地图 | 缩放存得住 | 同上 `zoom_is_saved` |
| diorama / 路标 | 死亡点 | 同上 `death_is_marked` |
| | 世界里看得到 | 同上 `points_show_in_world` |

另加：`mods/diorama/tests/scenario/earth_map.rs` 是原来的 `scenario_earth_map.rs`，跟着地图走；`config.rs`、`places.rs`、`tiles.rs` 的单元测试也跟着走，断言没改。

## 测试抓到的

- `points_show_in_world`：测试辅助 `modtest::client::draw_hud` 只画原来的图层表，漏了 `add_gui_layer` 插进去的层，路标画不出来。辅助改成走完整的图层表；游戏本身走的一直是完整的。

## 截图

调试版客户端、原版地形、`--mods diorama`，看过，正常：按 M 的世界地图画得出来，没加载到的地方是纯绿的底，写着「正在加载细节…」；右上角的小地图有地形、朝北的标记和坐标。路标的画面没有拍，由场景测试守。
