# net-tuning 设计

## Context

`net-transport` 的归档记了两件等用户定的事：BBR 要不要做默认，压缩要不要换。两件都定了。

## Decisions

### D1 默认 BBR

只改 `Limits::default()`。服务端和客户端各管自己发的方向，两边用同一个默认值。`quinn` 把 BBR 标成实验性的，之前没量过带宽占满时的表现；这次给 `net_bench latency` 加 `--bandwidth`，数字在 `bench.md`。

### D2 LZ4 块

- 用 `lz4_flex` 的块格式，不用帧格式：帧头和校验用不上，外面已经有长度，TLS 已经有校验。
- 线上：4 字节小端的原长，加 LZ4 块。和以前一样，不变小就原样发。
- 只开 `safe-encode`、`safe-decode`，收到的坏数据不会碰到 `unsafe`。
- 解压前先查声明的长度：LZ4 一个字节最多解出 255 个，声明的超过 `255 × 压缩后长度` 的直接报错，再按声明的长度分配。对方发 N 字节最多让这边分配 255 N 字节，并且不超过单条上限。以前边解边长是因为 zstd 没有这样的上界。

### D3 跳过压缩

`net::Packet` 加 `fn precompressed(&self) -> bool`，默认假。`protocol` 的包在登记时标 `PacketSpec::precompressed()`，`Frame` 照它回答。标了的包内容自己带压缩后的字节，由那种包的编码器决定格式。

不做成"传输层收现成的 LZ4 块"：包号和通道头在最前面，每个阶段不同，整条消息没法在上层先压好。

## Risks / Trade-offs

- [LZ4 对很小的文字压得没有 zstd 好] → 阈值是 1 KiB，大的主要是区块、注册表和标签；数字见 `bench.md`。
- [BBR 会不会挤占别的流量没量] → 记 `debt.md`。
