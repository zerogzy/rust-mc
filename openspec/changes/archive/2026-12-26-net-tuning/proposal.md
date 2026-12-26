# net-tuning：默认 BBR，压缩换 lz4

## Why

用户 2026-12-26 09:00："联机问题，默认就用BBR"。09:30："联机选型按你推荐的来"；联机乙 09:07 量了发区块的数据，`lz4_flex` 比现在的 `ruzstd` 最快档压得更小、压缩快约 20 倍。

发区块时一列要发给好几个玩家，在传输层压就每人压一次；要能由上层压好一次，传输层不再压。

## What Changes

- QUIC 默认的拥塞控制从 Cubic 换成 BBR（`Limits::congestion`），Cubic 还能选。
- 可靠消息的压缩从 zstd 换成 LZ4 块格式，去掉 `ruzstd`。线上格式变了，传输版本加一。
- 消息可以声明自己已经压过（`net::Packet::precompressed`、`protocol::PacketSpec::precompressed`），传输层原样发。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-transport`: 默认拥塞控制、压缩算法、跳过压缩
- `net-protocol`: 包的登记能标"已经压过"

## Impact

- `crates/net`、`crates/protocol`。依赖：加 `lz4_flex`（纯 Rust，关掉 `unsafe` 的默认实现），去掉 `ruzstd`。
- 联机还没接进游戏，没有旧的客户端在用。
