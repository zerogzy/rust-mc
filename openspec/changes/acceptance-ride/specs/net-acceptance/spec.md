## ADDED Requirements

### Requirement: 骑乘的几项

总验收 SHALL 有 `ride`（QUIC）、`ride-ws`（WebSocket）两轮，和隔着坏线路的 `ride-bad`、`ride-ws-bad`，只核对骑乘：三个进程都装 `betteranimalsplus`（能骑着走的驯鹿在那里，默认不装），用两个真客户端，上坐骑、走、跳、下来都走玩家的输入，按两边各自画面里的数据判断。

#### Scenario: 一个骑一个看
- **WHEN** Alice 点驯鹿骑上去，按住前进、按住疾跑前进、边走边跳，再按潜行下来
- **THEN** Bob 每次都看到 Alice 在同一只驯鹿背上、驯鹿跟着走到同一处；路上服务器一次也没有拉回；下来以后 Bob 看到驯鹿背上没有人

#### Scenario: 两个人都骑着，一个断线
- **WHEN** Alice 骑着时 Bob 骑上另一只驯鹿，然后 Bob 断开，再重新进来
- **THEN** 两个人都看得到对方骑着哪只；Bob 断开后 Alice 看到 Bob 和他的驯鹿都没了，她自己还骑着；Bob 重进时在自己的驯鹿背上，Alice 也看到，世界里还是两只驯鹿
