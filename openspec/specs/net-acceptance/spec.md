# net-acceptance Specification

## Purpose

联机总验收：一个专用服务器进程加两个客户端进程，不用人看着，自己连、自己玩、自己核对，每合一块联机的功能就知道离"两个人能一起玩"还差什么。

## Requirements

### Requirement: 联机总验收

程序 `net_acceptance` SHALL 起一个专用服务器进程和两个客户端进程，QUIC 和 WebSocket 各走一遍，不用人看着，按两个客户端各自画面里的数据逐项核对下面的场景。单人的平地世界 SHALL 先走一遍同样的聊天、命令、挖、放和开箱子。全部符合时退出码 MUST 是 0，否则 MUST 是 1，并写明哪一轮、哪一项、差在哪里。

#### Scenario: 一起玩
- **WHEN** 两个人用命令站到一起，各说一句话，一个挖一格、一个放一格，同时打开同一个箱子，一个往里放钻石，再各打对方一下
- **THEN** 两个人都看得到对方站在哪里、对方说的话、挖掉和放上的方块、箱子里的钻石，被打的人掉血

#### Scenario: 被踢和重连
- **WHEN** 服务器踢掉其中一个人，他点回列表再连一次
- **THEN** 他的断开页写着踢他的原因，另一个人看到他离开，他重新进得来

#### Scenario: 服务器没了
- **WHEN** 服务器正常停下；再开起来等两个人都进来，进程突然被结束
- **THEN** 两次里两个人都到断开页，写着原因

### Requirement: 还没做到的项

还没做到的项 SHALL 写在程序的一张表里，标着由哪个变更补上。表里的项没过时 MUST NOT 算失败；过了 MUST 算失败，并说要删掉哪一行。单人那一轮 MUST NOT 用这张表。

#### Scenario: 补上了没删
- **WHEN** 一项还在表里，而它这次过了
- **THEN** 退出码是 1，输出写明这一项过了、该删掉哪一行

### Requirement: 装着模组的两轮

总验收 SHALL 有 `mods`（QUIC）、`mods-ws`（WebSocket）两轮：把客户端 `run/mods/` 里的 jar 复制给服务器，两个客户端也装着它们，逐项核对同 `quic`。`run/mods/` 里没有要跑 Java 的 jar 时 MUST 算失败。别的几轮 SHALL 不装 jar。

#### Scenario: 装着一样的 jar 一起玩
- **WHEN** 跑 `net_acceptance mods` 和 `net_acceptance mods-ws`
- **THEN** 服务器装上了至少一个 Java 模组，每一项都过，退出码是 0

### Requirement: 局域网一轮

总验收 SHALL 有 `lan` 一轮：一个客户端开单人世界并对局域网开放，另一个客户端照端口连进来，核对进来、聊天、互相看得见、挖、放、同一个箱子、互相打得到、来客离开和重连、房主关闭世界时来客有提示。

#### Scenario: 走一遍
- **WHEN** 跑 `net_acceptance lan`
- **THEN** 每一项都过，结束时没有留下进程和端口

### Requirement: 换服务器一项

总验收的 `quic`、`ws`、`mods`、`mods-ws` 四轮 SHALL 核对换服务器：另起一个 `accepts-transfers=true` 的服务器，把 Bob 转过去，再转回来。

#### Scenario: 转过去，转不回来

- **WHEN** 第一个服务器把 Bob 转到第二个，第二个又把他转回第一个，第一个没有开 `accepts-transfers`
- **THEN** Bob 进了第二个服务器；转回来时停在断开页，原因是 `multiplayer.disconnect.transfers_disabled`；他自己再连第一个进得去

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

### Requirement: 骑乘的几项

连专用服务器的每一轮 SHALL 用两个真客户端核对骑乘，三个进程都装着 `betteranimalsplus`（能骑着走的驯鹿在那里，默认不装）：上坐骑、走、跳、下来都走玩家的输入，按两边各自画面里的数据判断。

#### Scenario: 一个骑一个看
- **WHEN** Alice 点驯鹿骑上去，按住前进、按住疾跑前进、边走边跳，再按潜行下来
- **THEN** Bob 每次都看到 Alice 在同一只驯鹿背上、驯鹿跟着走到同一处；路上服务器一次也没有拉回；下来以后 Bob 看到驯鹿背上没有人

#### Scenario: 两个人都骑着，一个断线
- **WHEN** Alice 骑着时 Bob 骑上另一只驯鹿，然后 Bob 断开，再重新进来
- **THEN** 两个人都看得到对方骑着哪只；Bob 断开后 Alice 看到 Bob 和他的驯鹿都没了，她自己还骑着；Bob 重进时在自己的驯鹿背上，Alice 也看到，世界里还是两只驯鹿

### Requirement: 长时间在线的两轮

总验收 SHALL 有 `long`（QUIC）、`long-ws`（WebSocket）两轮：一个专用服务器进程，三个客户端进程，一起在线二十分钟以上。不写轮次时 MUST NOT 跑它们。后面写了分钟数的 SHALL 只跑那么久，不满二十分钟时 MUST 写明不算验收。

#### Scenario: 一直一起玩

- **WHEN** 三个人二十分钟里轮流说话、放一格、挖一格、开箱子，动物不断地来、走动、被清掉
- **THEN** 每一次别人都看得到，服务器里的方块和箱子也是那样；每分钟比一次，每个人画面里近处的动物、掉落物和别的玩家与服务器的一一对得上，不多也不少；每个客户端手里的区块数、实体数不超过上限

#### Scenario: 服务器的内存

- **WHEN** 一轮从头跑到尾
- **THEN** 输出写着服务器进程开头、中间、结尾的内存；最后四分之一的平均比第二个四分之一高出 64 MB 以上时算没过

#### Scenario: 走远再回来

- **WHEN** 一个人走到视距以外 300 格远，别人在他走后改了一格，他再走回来
- **THEN** 走远时他手里没有出生点那一列，也看不到那里的人和牛；回来以后区块、改过的那一格、人和牛都在；他走过的远处服务器也卸掉了；路上没有被服务器挪过

#### Scenario: 退出再进来

- **WHEN** 在线二十分钟以后，一个人退出服务器再连进来
- **THEN** 他不在时别人看不到他；回来后位置、模式、背包和退出前一样，别人看到的他只有一个，站在原处
