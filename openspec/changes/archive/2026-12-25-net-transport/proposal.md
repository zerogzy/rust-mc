## Why

`docs/总纲/计划.md`「架构」第 6 节定了联机的做法，但工作区里还没有任何网络代码。先做最底下的传输层：上层只看到"连接、通道、消息"，走内存、UDP（QUIC）还是 WebSocket 由实现决定。用户要求底层用 UDP、为了套 CDN 也支持 WebSocket；QUIC 是规划会话推荐的，用户还没回，所以传输层做成接口，换协议只换一个实现。

## What Changes

- 新 crate `crates/net`：面向连接、按消息收发的接口，不阻塞调用线程，有背压和统计。
- 三个实现：内存通道（单人，不序列化）、QUIC（`quinn`）、WebSocket（`ws://`、`wss://`）。
- 握手：传输版本、游戏版本、上层自己的检查；超时、连接数、收发限速、消息大小上限；大消息压缩。
- 证书三种用法：正式证书、认指纹、不验证（只许回环地址）。
- 客户端按顺序试一串地址；服务端可以同时监听 QUIC 和 WebSocket。
- 坏网络模拟、回显服务器、机器人压测、延迟和吞吐的基准程序。
- `计划.md`「架构」第 6 节加上 WebSocket 传输。

不接进游戏：`client`、`sim`、`server` 的行为不变，也没有 crate 依赖它。

## Capabilities

### New Capabilities

- `net-transport`: 联机的传输层：连接、通道、消息、背压、握手、证书、选路和保护。

### Modified Capabilities

无。

## Impact

- 新增 `crates/net`；`Cargo.lock` 多出 `quinn`、`tokio-tungstenite`、`tokio-rustls`、`rcgen`、`ruzstd` 和它们的依赖（清单在 design.md）。
- `docs/总纲/计划.md`、`README.md` 各加一行。
- 没有存档、画面、玩法上的影响。
