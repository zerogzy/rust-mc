## ADDED Requirements

### Requirement: 坏线路的两轮

总验收 SHALL 有 `quic-bad`、`ws-bad` 两轮：两个客户端经中继连服务器，每个方向延迟 50 毫秒、抖动 10 毫秒、丢 2%，逐项核对同 `quic`、`ws`，等待的时限也一样。

#### Scenario: 丢包时一起玩

- **WHEN** 跑 `net_acceptance quic-bad` 和 `net_acceptance ws-bad`
- **THEN** 每一项都过，走路和边跑边跳都没有被服务器挪过，退出码是 0

### Requirement: 用 Java 模组的方块

`mods`、`mods-ws` 两轮 SHALL 核对一个人放下 Java 模组的方块、另一个人用它。

#### Scenario: 活板门

- **WHEN** Alice 放一个 `mcwtrpdoors:oak_barn_trapdoor`，Bob 空手右键它
- **THEN** 两个人都看到那一格是它，然后都看到它开着
