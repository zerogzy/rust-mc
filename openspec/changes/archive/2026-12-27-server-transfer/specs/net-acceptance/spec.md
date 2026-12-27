## ADDED Requirements

### Requirement: 换服务器一项

总验收的 `quic`、`ws`、`mods`、`mods-ws` 四轮 SHALL 核对换服务器：另起一个 `accepts-transfers=true` 的服务器，把 Bob 转过去，再转回来。

#### Scenario: 转过去，转不回来

- **WHEN** 第一个服务器把 Bob 转到第二个，第二个又把他转回第一个，第一个没有开 `accepts-transfers`
- **THEN** Bob 进了第二个服务器；转回来时停在断开页，原因是 `multiplayer.disconnect.transfers_disabled`；他自己再连第一个进得去
