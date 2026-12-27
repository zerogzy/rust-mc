## ADDED Requirements

### Requirement: 在外面设好的线路上压测

`net_bench` 的延迟和吞吐两项 SHALL 能不经自带的坏网络，直接走系统的网络栈，线路的延迟、丢包、带宽由外面设；SHALL 能只跑一种协议。服务端进程的 CPU 和内存在 Windows 和 Linux 上都 MUST 报得出来。

#### Scenario: 走系统的网络栈

- **WHEN** 跑 `net_bench latency --wire 直连 --kind ws --conns 1 --seconds 1`
- **THEN** 表里只有一行，线路写着「直连」，协议是 WebSocket，可靠消息全部收到，退出码是 0

#### Scenario: Linux 上的用量

- **WHEN** 在 Linux 上跑 `net_bench load`
- **THEN** 每一行的 CPU 和内存都大于 0

#### Scenario: 写错种类

- **WHEN** 跑 `net_bench latency --kind reno`
- **THEN** 说明不认识这个种类，退出码不是 0
