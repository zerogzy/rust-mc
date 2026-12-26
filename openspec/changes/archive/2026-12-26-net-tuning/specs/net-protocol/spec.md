## ADDED Requirements

### Requirement: 已经压过的包

包的登记 SHALL 能标明内容已经压过，这样的包传输层不再压缩。

#### Scenario: 标了的不再压

- **WHEN** 登记两种内容相同的包，一种标了已经压过、一种没标，各发一个 1 MiB 的重复数据（QUIC）
- **THEN** 两个都收到、内容不变；标了的实际发出不少于 1 MiB，没标的不到 200 KB
