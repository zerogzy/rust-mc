# 自查

| 需求 | 场景 | 测试 |
|---|---|---|
| net-transport / 拥塞控制 | 默认值 | `scenario_net_limits::default_congestion` |
| | 丢包时不掉速 | `scenario_net_limits::fast_despite_loss` |
| net-transport / 压缩 | 大消息压缩 | `scenario_net_channels::large_messages_are_compressed`（原有） |
| | 已经压过的不再压 | `scenario_net_limits::precompressed_is_sent_as_is` |
| net-protocol / 已经压过的包 | 标了的不再压 | `scenario_protocol_codec::precompressed_packets_are_not_compressed` |

- 场景测试由子代理照规格写，主代理没有改它的断言。原有测试里手拼的 zstd 帧由主代理换成手拼的 LZ4 块（只换拼字节的函数），断言没动，坏帧那 10 种都还报错。
- 收到的坏数据：声明的长度先过单条上限，再过 255 倍，才分配；`lz4_flex` 只开了 `safe-*`。解出来短了、长了都是错误（单元测试 `limits`、`corrupt_data_never_panics`）。
- 255 倍那一处没有测试守着：去掉以后坏消息照样报错，只是会先分配声明的那么多内存（不超过单条上限 8 MB）。
- 变异检查没有另跑：三处改动各有直接断言它的测试（默认值、压过的发出字节数、版本号由握手测试比较）。
- 改文件用了带唯一性断言的 python 脚本，改完看过 diff。
