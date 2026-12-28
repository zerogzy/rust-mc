# 自查：cc-system-devices-mod

照冲刺「临时例外」第 2 条：自查一次，不开审查子代理。

## 场景对照

| 能力 / 需求 | 场景 | 测试 |
|---|---|---|
| cc-system-devices / 系统电脑方块 | 三个场景 | `blocks.rs` 的 `拆掉和中键`、`拆了再放`、`红石进出` |
| / 终端界面 | 七个场景 | `typing.rs` 里同名 |
| / 联机 | 三个场景 | `online.rs` 里同名 |
| / 口袋电脑 | 口袋电脑、换下去了 | `online.rs` 的 `口袋电脑`（后一个是它的末尾） |
| / 声音 | 扬声器、放音乐 | `online.rs` 里同名 |
| mod-map-like-items | 版本变了才重画 | `client` 的 `scenario_mod_map_like` |
| mod-sound-streams | 接着放、停 | `modapi` 的 `streams_keep_their_order` |
| mod-block-hooks | 给一面红石、带着数据掉落 | `blocks.rs` 的 `红石进出`、`拆了再放` |
| integrated-server | 快捷栏上方的提示、铲子用坏了 | 原来的两条 |

没写程序名的都在 `mods/cc_system_devices/tests/scenario/`。原来的四条联机场景和六条单人场景都跟着搬了，两边的消息在测试里都写成字节再读回来；真的走网络那一段由 `mod-payloads` 的测试守着。
