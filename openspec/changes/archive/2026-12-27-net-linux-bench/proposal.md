# 传输层在真的 Linux 网络上量一遍（net-linux-bench）

## Why

传输层的数字都是在 Windows 本机回环上量的，三件事不知道：

- 默认的 BBR 和别的流量共用一条占满的线路时，会不会把别人挤掉。`quinn` 把它的 BBR 标成实验性的。
- 丢包下 WebSocket 的数字来自 `netsim` 里的 TCP 模型，没和真的 TCP 对过。
- 服务器多半跑在 Linux 上，压测没在 Linux 上跑过，CPU 和内存那两列在 Linux 上是 0。

## What Changes

- `net_bench` 的 `latency`、`throughput` 加 `--wire`（不用自带的坏网络，线路由外面的 `tc netem` 设）和 `--kind`（只跑一种）；`load` 在 Linux 上报出 CPU 和内存。
- 加脚本 `tools/bench/net-linux.sh`：在一个独立的网络空间里设好线路，依次量三件事，打印成表。
- 数字和结论写进这个变更的 `bench.md`。默认的拥塞控制不在这个变更里改：数字说明该改时，写清楚再问用户（默认 BBR 是用户 2026-12-26 定的）。

量法：

1. **抢带宽**：线路 20 Mbit/s、往返 50 毫秒，排队长度取 1 倍和 4 倍带宽时延积。QUIC+BBR、QUIC+Cubic、WebSocket 各自和一条 iperf3（TCP Cubic）同时灌 30 秒，看各分到多少；再拿两条 iperf3 互相抢作对照，另一条用 Cubic 和内核自带的 BBR 各一次。每格 3 轮。线路设在收包的一侧：设在发包的出口的话，丢包时系统会当场告诉本机的 TCP，QUIC 却不知道，量出来 QUIC 用 Cubic 都能把 TCP 挤到 0.7 Mbit/s。
2. **游戏的流量遇上下载**：同一条线路，游戏每秒 200 KB 大块数据加每 50 毫秒的小消息，旁边一条 iperf3 灌满，看小消息的延迟。
3. **模型对真的**：往返 50 毫秒，丢包 0、1、5、10%，同一台机器上先跑模型、再跑真的 TCP，比延迟和吞吐。
4. **Linux 压测**：`load`，100 和 500 个机器人。
5. 服务器在 Linux、客户端在 Windows，跨机器跑一次机器人，确认两边连得通、数字和第 4 项同量级。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `net-transport`：压测要能在外面设好的线路上跑，Linux 上报得出 CPU 和内存。

## Impact

`net` 的 `net_bench`（只是压测程序）、`tools/bench/`。没有新依赖。虚拟机 `rmc-linux-test` 只在量的时候开。
