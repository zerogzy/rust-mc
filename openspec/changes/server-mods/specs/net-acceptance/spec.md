## ADDED Requirements

### Requirement: 装着模组的一轮

总验收 SHALL 有一轮 `mods`：把客户端 `run/mods/` 里的 jar 复制给服务器，两个客户端也装着它们，走 QUIC，逐项核对同 `quic`。`run/mods/` 里没有要跑 Java 的 jar 时 MUST 算失败。别的几轮 SHALL 不装 jar。

#### Scenario: 装着一样的 jar 一起玩
- **WHEN** 跑 `net_acceptance mods`
- **THEN** 服务器装上了至少一个 Java 模组，每一项都过，退出码是 0
