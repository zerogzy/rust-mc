## ADDED Requirements

### Requirement: 拥塞控制

QUIC 连接 SHALL 默认用 BBR 控制发送速度，配置里能换成 Cubic。

#### Scenario: 默认值

- **WHEN** 用默认的上限配置
- **THEN** 拥塞控制是 BBR

#### Scenario: 丢包时不掉速

- **WHEN** 经一个往返 50 毫秒、随机丢包 5% 的中继，用默认配置的 QUIC 发 10 MB 压不动的数据
- **THEN** 内容不变，10 秒内发完

## MODIFIED Requirements

### Requirement: 压缩

可靠通道上超过阈值的消息 SHALL 用 LZ4 压缩，压了不变小的 SHALL 原样发。消息声明自己已经压过时，传输层 SHALL 原样发。

#### Scenario: 大消息压缩

- **WHEN** 阈值 1 KiB，发一条 1 MiB 的重复数据，再发一条 1 MiB 的随机数据（QUIC 和 WebSocket）
- **THEN** 两条内容都不变；前一条实际发出的字节数不到 200 KB，后一条在 1 MiB 到 1.3 MiB 之间

#### Scenario: 已经压过的不再压

- **WHEN** 阈值 1 KiB，发一条声明已经压过的消息，内容是 1 MiB 的重复数据（QUIC 和 WebSocket）
- **THEN** 内容不变，实际发出的字节数不少于 1 MiB
