# 自己对照一遍

照冲刺的做法不派审查子代理。逐项对着 26.3 的源码和 jar 里的 `core/clouds.vsh`、`core/clouds.fsh`、`dimension_type/overworld.json`、`timeline/day.json` 看。

## 场景和测试

| 场景 | 测试 |
|---|---|
| 每刻挪多少 | `gfx::post::clouds::tests::one_cell_in_400_ticks` |
| 走完一圈 | `gfx::post::clouds::tests::wraps_after_the_whole_texture` |
| 离原点很远 | `gfx::post::clouds::tests::exact_far_away` |
| 改时间云不跳 | `client::replica::level::tests::clouds_ignore_the_time_of_day` |
| 冻结时不抖 | `client::replica::level::tests::clouds_hold_still_when_frozen` |
| 默认值、存下来读回来 | `client::options::tests::cloud_options_default_and_round_trip` |
| 点一下换一档 | `client::options::tests::cloud_button_cycles_like_vanilla` |
| 和面板参数一起 | `gfx::post::clouds::tests::settings_and_panel_together` |
| 下雨打雷 | `client::weather::tests::clouds_turn_gray_in_rain_and_thunder` |

## 对照的结果

| 项 | 26.3 | 这里 |
|---|---|---|
| 一格 12×12、厚 4，alpha < 10 是空 | `CELL_SIZE_IN_BLOCKS`、`HEIGHT`、`isCellEmpty` | 一样，原来就是 |
| 位置 | `prepare`，双精度，世界的刻数 | 这次改成一样 |
| 范围 | x² + z² ≤ r²，r = ⌈距离 × 16 / 12⌉ | 一样，原来就是 |
| 侧面、云里的内侧面 | `buildExtrudedCell` | 一样，原来就是 |
| 亮度 | 底 0.7、顶 1、南北 0.8、东西 0.9；流畅全是 1 | 一样，原来就是 |
| 淡出 | 透明度 × (1 − 距离 / min(云距离 × 16, 2048)) | 一样，按像素算不按顶点 |
| 颜色 | `#CCFFFFFF` × 时间线，雨 (0.24, 0.5)，雷 (0.095, 0.94) | 一样，原来就是，这次加了测试 |
| 设置 | 关、流畅、高品质；2～128，默认高品质、128 | 这次加 |

有意不一样的四条见 `design.md` D5，都是早就有的。

## 跑过的

- CI `52199450311`（`c932cad1`）：两半都过。
- 变异检查，CI `52199462504`：`cloud_time` 换回一天里的时刻，1379 条过、2 条败，败的是「改时间云不跳」和「冻结时不抖」。后一条的测试里刻数是 500、时刻是 0，也守着用哪个钟，所以一起败；tasks.md 写的"只有它败"估少了一条。
- 截图 14 张，CI 编的 exe，在 `rust-mc-wt\demo\vanilla-clouds图\`，逐张看过：
  - 白天、日落、夜里三张只差时刻，云在同一个位置，颜色跟着时间线变暗；
  - 云下、云上看到的面和亮度对，流畅是没有厚度的平面，关掉以后没有云，距离 32 时远处淡没了；
  - 雨里变灰、雷雨里更暗；没选预设（默认设置）和预设 `原版` 一样；联机的画面里有云；
  - 视频设置页有「云：高品质」「云层距离：128个区块」，先后和原版一样。
- 没拍到的：相机钻在一块云里面（「inside」那张在云的高度上，但不在云里），内侧面只对过源码；云在走是单项测试守的，截图是静止的。
- 帧时间：CI 编的 exe，改前 `77f11425`、改后 `c932cad1`，`--bench 6 --preset 原版 --view 12 --lod 0 --time 6000 --size 1600x900`，占满编译位子，三个轮流 5 轮，下面是各轮 p50 的中位数：

  | | 一帧（ms） | GPU（ms） | 其中云 |
  |---|---|---|---|
  | 改前 | 0.302 | 0.289 | 0.04 |
  | 改后 | 0.298 | 0.286 | 0.03 |
  | 改后，云关掉 | 0.239 | 0.223 | 0.03 |

  没有变慢。整个云一帧约 0.06 ms；关掉时那一遍还在跑，分段里省不掉。
